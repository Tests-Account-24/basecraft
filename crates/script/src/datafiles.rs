//! Data file steps (188–199), PDF documents (242–247), Go to List of
//! Records, Configure Persistent Data and the container inserts added
//! after M5. Storage and behaviour as FileMaker 26 showed them (FORMAT.md
//! §8, `tools/oracle/datafiles`): a path list in `[128]` key 130 (option
//! `0x20`), the file id at parameter 0, a second number at parameter 1
//! (option `0x8000`), the target a variable (`[160]` key 1) or the inline
//! field, the character set in bytes 22–23.

use fmstore::runtime::datasteps;
use std::collections::{BTreeMap, HashSet};

use super::*;
use crate::files::{CONFIRM, FILE_MISSING, decode_path_list};

pub const INSERT_OBJECT: u16 = 78;
pub const INSERT_PDF: u16 = 158;
pub const INSERT_AUDIO_VIDEO: u16 = 159;
pub const GET_FILE_EXISTS: u16 = 188;
pub const GET_FILE_SIZE: u16 = 189;
pub const CREATE_DATA_FILE: u16 = 190;
pub const OPEN_DATA_FILE: u16 = 191;
pub const WRITE_DATA_FILE: u16 = 192;
pub const READ_DATA_FILE: u16 = 193;
pub const GET_DATA_FILE_POSITION: u16 = 194;
pub const SET_DATA_FILE_POSITION: u16 = 195;
pub const CLOSE_DATA_FILE: u16 = 196;
pub const DELETE_FILE: u16 = 197;
pub const RENAME_FILE: u16 = 199;
pub const GO_TO_LIST_OF_RECORDS: u16 = 228;
pub const CONFIGURE_PERSISTENT_DATA: u16 = 238;
pub const PRINT_PDF: u16 = 242;
pub const CREATE_PDF: u16 = 243;
pub const APPEND_PDF: u16 = 244;
pub const CLOSE_PDF: u16 = 245;
pub const OPEN_PDF: u16 = 246;
pub const CANCEL_PDF: u16 = 247;

/// FileMaker 26's error codes for these steps.
mod err {
    pub const COMMAND_UNKNOWN: u32 = 4;
    pub const COMMAND_INVALID: u32 = 5;
    /// Requested data is missing: a read past the end of the file.
    pub const DATA_MISSING: u32 = 10;
    /// Invalid value: a negative position.
    pub const OUT_OF_RANGE: u32 = 14;
    /// File is locked or in use: Open Data File on an open file.
    pub const IN_USE: u32 = 300;
    /// Append PDF with no PDF open; Create / Open PDF with one open.
    pub const NO_PDF: u32 = 829;
    pub const PDF_OPEN: u32 = 833;
    /// Open / Append PDF of data that is not a PDF (SCR-23 §2.5).
    pub const NOT_A_PDF: u32 = fmstore::pdfsteps::NOT_A_PDF as u32;
}

/// Option bits (record bytes 24–27).
const CREATE_FOLDERS: u32 = 0x200;
const APPEND_LINE_FEED: u32 = 0x200;
/// The step holds its second number (position, count).
const SECOND: u32 = 0x8000;

/// An open data file: its FileMaker path and read-write position.
#[derive(Debug, Clone)]
pub(crate) struct DataFile {
    path: String,
    pos: usize,
}

/// What the engine keeps for these steps.
#[derive(Debug, Default)]
pub struct State {
    files: BTreeMap<u32, DataFile>,
    last_id: u32,
    /// Configure Persistent Data: (name, instance id, value), oldest first
    /// (ListPersistentDataIDs lists them in that order). Kept for the
    /// session, in memory.
    // ponytail: not saved with the file; FileMaker keeps them in the file.
    pub persistent: Vec<(String, String, Value)>,
    /// The PDF being built (Create / Open PDF), SCR-23's document.
    pdf: Option<fmstore::pdfsteps::PdfDoc>,
    /// SCH-05: the file's data sources (catalog `20`), their path lists.
    pub sources: BTreeMap<u32, Vec<fmstore::occurrences::SourcePath>>,
    /// SCH-05: the files Open File opened through a source (source, path):
    /// in `DatabaseNames`, not in `WindowNames`.
    pub open_sources: Vec<(u32, std::path::PathBuf)>,
    /// Rename File waits for the user's agreement: the new path, as
    /// evaluated the first time. Dropped when the step ends.
    pub(crate) rename_to: Option<String>,
}

/// Whether `id` is one of the steps run here.
pub fn handles(id: u16) -> bool {
    matches!(id, 78 | 158 | 159 | 188..=197 | 199 | 228 | 238 | 242..=247)
}

/// A step's target: the variable in `[160]` key 1 or the inline field.
pub(crate) fn target(s: &Step) -> Target {
    match s.raw_params.text(32) {
        Some(v) if !v.is_empty() => Target::Variable(v),
        _ => s.inline_field().map_or(Target::None, Target::Field),
    }
}

/// The step waits for the user to agree to a write outside the folder.
fn ask(path: &str) -> Flow {
    Flow::Suspend(
        Suspend::Ui(UiRequest::ConfirmFile {
            path: path.to_string(),
        }),
        Pending::Ui(UiPending::Retry(path.to_string())),
    )
}

/// `Err(CONFIRM)` becomes the confirmation, other errors stay.
pub(crate) fn write_result(r: Result<(), u32>, path: &str) -> Result<Flow, u32> {
    match r {
        Ok(()) => Ok(Flow::Next),
        Err(CONFIRM) => Ok(ask(path)),
        Err(e) => Err(e),
    }
}

/// [`write_result`] of a step's output file: a missing folder is 800, « unable
/// to create the file on this disk » (SCR-23 P14, SCR-24 E02; 🔸 the
/// steps other than Close PDF and Export Field Contents).
pub(crate) fn output_result(r: Result<(), u32>, path: &str) -> Result<Flow, u32> {
    let r = r.map_err(|e| match e {
        FILE_MISSING => crate::files::FILE_WRITE,
        e => e,
    });
    write_result(r, path)
}

/// Text in Write format `charset` (UTF-8 for 2, else UTF-16), a LF after
/// it when `lf` ([`datasteps::encode_data`]).
fn encode(text: &str, charset: u16, lf: bool) -> Vec<u8> {
    let f = if charset == datasteps::WRITE_UTF8 {
        datasteps::WRITE_UTF8
    } else {
        datasteps::WRITE_UTF16
    };
    datasteps::encode_data(text, f, lf)
}

/// The new path of Rename File: `name` in the folder of `path`.
fn renamed(path: &str, name: &str) -> String {
    match path.rfind(['/', ':']) {
        Some(i) => format!("{}{name}", &path[..=i]),
        None => name.to_string(),
    }
}

impl Engine {
    /// Runs the steps of this module.
    pub(crate) fn exec_files(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<Flow, u32> {
        let o = s.options;
        match s.id {
            // Insert Object (OLE) is obsolete in FileMaker 26: 4.
            INSERT_OBJECT => Err(err::COMMAND_UNKNOWN),
            INSERT_PDF | INSERT_AUDIO_VIDEO => {
                // No field in the step and none active: 3 (FileMaker 26).
                let f = crate::file_target(host, s)?;
                let (name, data) = host.pick_file(false).ok_or(error::USER_CANCELED)?;
                let file = calc::value::Container {
                    name,
                    data,
                    ..Default::default()
                };
                self.set_field(host, f, Value::Container(file))?;
                Ok(Flow::Next)
            }
            GET_FILE_EXISTS | GET_FILE_SIZE => {
                let path = self.paths(frame, s).into_iter().next().unwrap_or_default();
                let stat = host.file_stat(&path)?.filter(|x| !x.folder);
                let v = match (s.id, stat) {
                    (GET_FILE_EXISTS, st) => num(st.is_some() as usize),
                    (_, Some(st)) => num(st.size as usize),
                    (_, None) => return Err(FILE_MISSING),
                };
                self.put(host, frame, s, v)?;
                Ok(Flow::Next)
            }
            CREATE_DATA_FILE => {
                let path = self.paths(frame, s).into_iter().next().unwrap_or_default();
                let r = host.file_write(&path, &[], o & CREATE_FOLDERS != 0);
                write_result(r, &path)
            }
            OPEN_DATA_FILE => {
                let mut found = None;
                for path in self.paths(frame, s) {
                    if host.file_stat(&path)?.is_some_and(|x| !x.folder) {
                        found = Some(path);
                        break;
                    }
                }
                let path = found.ok_or(FILE_MISSING)?;
                if self.more.files.values().any(|f| f.path == path) {
                    return Err(err::IN_USE);
                }
                self.more.last_id += 1;
                let id = self.more.last_id;
                self.more.files.insert(id, DataFile { path, pos: 0 });
                self.put(host, frame, s, num(id as usize))?;
                Ok(Flow::Next)
            }
            WRITE_DATA_FILE => {
                let id = self.file_id(host, frame, s)?;
                let v = match target(s) {
                    Target::Variable(n) => variable(&self.session.globals, frame, &n),
                    Target::Field(f) => {
                        let v = self.shown_field_value(host, f);
                        Value::text(v.ok_or(error::RECORD_MISSING)?)
                    }
                    Target::None => Value::empty(),
                };
                let lf = o & APPEND_LINE_FEED != 0;
                let bytes = match (&v, s.arg) {
                    (Value::Container(c), 0 | 3) => [&c.data[..], &encode("", s.arg, lf)].concat(),
                    _ => encode(&engine::stored_text(&v, &host.db().locale), s.arg, lf),
                };
                let f = self.more.files.get(&id).ok_or(FILE_MISSING)?.clone();
                // 🔸 a position moved past the end: zeros up to it.
                if let Err(e) = host.file_write_at(&f.path, f.pos, &bytes) {
                    return write_result(Err(e), &f.path);
                }
                if let Some(x) = self.more.files.get_mut(&id) {
                    x.pos = f.pos + bytes.len();
                }
                Ok(Flow::Next)
            }
            READ_DATA_FILE => {
                let id = self.file_id(host, frame, s)?;
                let f = self.more.files.get(&id).ok_or(FILE_MISSING)?.clone();
                let data = host.file_read(&f.path)?;
                // No count: the whole file, whatever the position.
                let want = self.second(host, frame, s)?.map(|n| n.max(0.0) as usize);
                let (start, end) = datasteps::read_range(data.len(), f.pos, want, s.arg);
                let chunk = &data[start..end];
                let v = match s.arg {
                    1 | 2 => Value::text(datasteps::decode_data(chunk, s.arg)),
                    _ => {
                        let name = f.path.rsplit(['/', ':', '\\']).next().unwrap_or_default();
                        Value::Container(calc::value::Container {
                            name: name.to_string(),
                            data: chunk.to_vec(),
                            ..Default::default()
                        })
                    }
                };
                self.put(host, frame, s, v)?;
                if let Some(x) = self.more.files.get_mut(&id) {
                    x.pos = end;
                }
                if datasteps::short_read((start, end), want, s.arg) {
                    return Err(err::DATA_MISSING);
                }
                Ok(Flow::Next)
            }
            GET_DATA_FILE_POSITION => {
                let id = self.file_id(host, frame, s)?;
                let pos = self.more.files.get(&id).ok_or(FILE_MISSING)?.pos;
                self.put(host, frame, s, num(pos))?;
                Ok(Flow::Next)
            }
            SET_DATA_FILE_POSITION => {
                let id = self.file_id(host, frame, s)?;
                self.more.files.get(&id).ok_or(FILE_MISSING)?;
                let n = self.second(host, frame, s)?.unwrap_or(0.0);
                if n < 0.0 {
                    return Err(err::OUT_OF_RANGE);
                }
                if let Some(x) = self.more.files.get_mut(&id) {
                    x.pos = n as usize;
                }
                Ok(Flow::Next)
            }
            CLOSE_DATA_FILE => {
                let id = self.file_id(host, frame, s)?;
                self.more.files.remove(&id).ok_or(FILE_MISSING)?;
                Ok(Flow::Next)
            }
            DELETE_FILE => {
                let path = self.paths(frame, s).into_iter().next().unwrap_or_default();
                write_result(host.file_delete(&path), &path)
            }
            RENAME_FILE => {
                let from = self.paths(frame, s).into_iter().next().unwrap_or_default();
                let to = match (self.more.rename_to.take(), s.raw_params.calc(0)) {
                    (Some(to), _) => to,
                    (None, Some(c)) => {
                        let name = self.eval(host, frame, &c)?.to_text();
                        let name = name.trim();
                        // SCR-D1 R33: the file first (100), then its name.
                        let bad = match name {
                            "" => Some(crate::files::NAME_TAKEN),
                            n if cfg!(windows) && n.contains(['*', '?', '"', '<', '>', '|']) => {
                                Some(err::COMMAND_INVALID)
                            }
                            _ => None,
                        };
                        if let Some(code) = bad {
                            host.file_stat(&from)?.ok_or(FILE_MISSING)?;
                            return Err(code);
                        }
                        renamed(&from, name)
                    }
                    (None, None) => return Err(err::COMMAND_INVALID),
                };
                match host.file_rename(&from, &to) {
                    // Both paths must be agreed to, one after the other.
                    Err(CONFIRM) => {
                        let agreed = host.file_target(&from, false) != Err(CONFIRM);
                        let next = ask(if agreed { &to } else { &from });
                        self.more.rename_to = Some(to);
                        Ok(next)
                    }
                    r => r.map(|_| Flow::Next),
                }
            }
            GO_TO_LIST_OF_RECORDS => self.go_to_list(host, frame, s),
            CONFIGURE_PERSISTENT_DATA => {
                // [128] key 1 the name (required: 5), parameter 1 the
                // value (none: Delete Entry), parameter 2 the instance id.
                let name = s
                    .raw_params
                    .text(0)
                    .filter(|n| !n.is_empty())
                    .ok_or(err::COMMAND_INVALID)?;
                let id = match s.raw_params.calc(2) {
                    Some(c) => self.eval(host, frame, &c)?.to_text(),
                    None => String::new(),
                };
                let v = match s.raw_params.calc(1) {
                    Some(c) => Some(self.eval(host, frame, &c)?),
                    None => None,
                };
                let store = &mut self.more.persistent;
                let at = store.iter().position(|e| e.0 == name && e.1 == id);
                match (v, at) {
                    (Some(v), Some(i)) => store[i].2 = v,
                    (Some(v), None) => store.push((name, id, v)),
                    (None, Some(i)) => {
                        store.remove(i);
                    }
                    // Deleting a missing entry: 10 (Claris help).
                    (None, None) => return Err(err::DATA_MISSING),
                }
                Ok(Flow::Next)
            }
            CREATE_PDF => {
                if self.more.pdf.is_some() {
                    return Err(err::PDF_OPEN);
                }
                let date = print::pdf_date(host.db()).pdf();
                // `D:yyyymmddhhmmss`, no offset (SCR-23 §2.6).
                let date = date.get(..16).unwrap_or(&date).to_string();
                self.more.pdf = Some(fmstore::pdfsteps::PdfDoc::new(date));
                Ok(Flow::Next)
            }
            OPEN_PDF => {
                if self.more.pdf.is_some() {
                    return Err(err::PDF_OPEN);
                }
                let doc = self.pdf_source(host, frame, s)?;
                let doc = fmstore::pdfsteps::PdfDoc::open(&doc, String::new());
                self.more.pdf = Some(doc.ok_or(err::NOT_A_PDF)?);
                Ok(Flow::Next)
            }
            APPEND_PDF => {
                if self.more.pdf.is_none() {
                    return Err(err::NO_PDF);
                }
                let doc = self.pdf_source(host, frame, s)?;
                if let Some(p) = self.more.pdf.as_mut() {
                    p.append(&doc).ok_or(err::NOT_A_PDF)?;
                }
                Ok(Flow::Next)
            }
            CLOSE_PDF => {
                let pdf = self.more.pdf.as_ref().ok_or(err::COMMAND_INVALID)?.write();
                // Root key 139: 0 a file, 1 the target (field or variable).
                if self.from(s) == 1 {
                    // SCR-23 §2.1: *Nom de fichier*, part `0001`.
                    let name = match s.raw_params.calc(1) {
                        Some(c) => self.eval(host, frame, &c)?.to_text(),
                        None => String::new(),
                    };
                    let v = Value::Container(calc::value::Container {
                        name: match name.trim().is_empty() {
                            true => "Untitled.pdf".into(),
                            false => name,
                        },
                        data: pdf,
                        ..Default::default()
                    });
                    self.put(host, frame, s, v)?;
                    self.more.pdf = None;
                    return Ok(Flow::Next);
                }
                let path = self.paths(frame, s).into_iter().next();
                let Some(path) = path else {
                    self.more.pdf = None;
                    return ui_done(UiRequest::PdfDocument {
                        path: None,
                        data: pdf,
                        print: false,
                    });
                };
                let r = host.file_write(&path, &pdf, o & CREATE_FOLDERS != 0);
                if r.is_ok() {
                    self.more.pdf = None;
                }
                output_result(r, &path)
            }
            CANCEL_PDF => {
                self.more.pdf = None;
                Ok(Flow::Next)
            }
            PRINT_PDF => {
                let data = self.pdf_source(host, frame, s)?;
                ui_done(UiRequest::PdfDocument {
                    path: None,
                    data,
                    print: true,
                })
            }
            _ => Err(error::UNAVAILABLE),
        }
    }

    /// The step's path list, its variables replaced ([`expand`]); one entry
    /// per line.
    pub(crate) fn paths(&self, frame: &Frame, s: &Step) -> Vec<String> {
        let list = s
            .raw_params
            .get(&[128], 130)
            .map(|b| decode_path_list(&b))
            .unwrap_or_default();
        let lines = |p: String| expand(&self.session.globals, frame, &p);
        list.into_iter().flat_map(lines).collect()
    }

    /// A step whose file the host writes itself: its request with the first
    /// path of the step (none: the host asks) as the local path, once the
    /// user agreed to one outside the file's folder. It asks too when the
    /// path leads nowhere: the web build, or a relative path in a file never
    /// saved. A host with no file system gets the path as stored.
    pub(crate) fn output(
        &mut self,
        host: &mut dyn Host,
        frame: &Frame,
        s: &Step,
        request: impl FnOnce(Option<String>) -> UiRequest,
    ) -> Result<Flow, u32> {
        let path = self.paths(frame, s).into_iter().next();
        let path = match path.filter(|_| !cfg!(target_arch = "wasm32")) {
            None => None,
            Some(p) => match host.file_target(&p, s.options & 0x200 != 0) {
                Ok(t) => Some(t.to_string_lossy().into_owned()),
                Err(CONFIRM) => return Ok(ask(&p)),
                Err(crate::error::UNAVAILABLE) => Some(p),
                Err(FILE_MISSING)
                    if host.database_folder().is_none()
                        && crate::files::resolve(&p, None).is_none() =>
                {
                    None
                }
                Err(e) => return output_result(Err(e), &p),
            },
        };
        Ok(Flow::Suspend(
            Suspend::Ui(request(path)),
            Pending::Ui(UiPending::Done),
        ))
    }

    /// The file id at parameter 0 (an unknown id: 100).
    fn file_id(&mut self, host: &mut dyn Host, frame: &mut Frame, s: &Step) -> Result<u32, u32> {
        let c = s.raw_params.calc(0).ok_or(FILE_MISSING)?;
        let v = self.eval(host, frame, &c)?.to_text();
        v.trim().parse().map_err(|_| FILE_MISSING)
    }

    /// The second number (parameter 1), when option `0x8000` says it is set.
    fn second(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<Option<f64>, u32> {
        if s.options & SECOND == 0 {
            return Ok(None);
        }
        match s.raw_params.calc(1) {
            Some(c) => {
                let v = self.eval(host, frame, &c)?;
                Ok(Some(crate::number(host.db(), &v).unwrap_or(0.0)))
            }
            None => Ok(None),
        }
    }

    /// Root key 139 of the PDF steps, 132 of Print PDF: 0 a file, 1 a
    /// field or variable.
    fn from(&self, s: &Step) -> u32 {
        let key = if s.id == PRINT_PDF { 132 } else { 139 };
        s.raw_params
            .get(&[], key)
            .and_then(|b| b.try_into().ok())
            .map_or(0, u32::from_be_bytes)
    }

    /// The PDF a step reads: its file, or its field or variable.
    fn pdf_source(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<Vec<u8>, u32> {
        if self.from(s) == 1 {
            let v = match target(s) {
                Target::Variable(n) => variable(&self.session.globals, frame, &n),
                Target::Field(f) => {
                    let (table, rec) = Self::field_record(host, f)?;
                    let rep = f.repetition.max(1) as u32;
                    host.db()
                        .shown_value(table, rec, f.field, rep, None)
                        .unwrap_or_else(Value::empty)
                }
                Target::None => return Err(err::COMMAND_INVALID),
            };
            return match v {
                Value::Container(c) if !c.data.is_empty() => Ok(c.data),
                // SCR-23 P15: an empty variable.
                _ => Err(fmstore::pdfsteps::EMPTY_SOURCE.into()),
            };
        }
        let mut last = FILE_MISSING;
        for path in self.paths(frame, s) {
            match host.file_read(&path) {
                Ok(b) => return Ok(b),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Stores `v` in the step's target (variable or field).
    fn put(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
        v: Value,
    ) -> Result<(), u32> {
        match target(s) {
            Target::Variable(name) => {
                self.put_var(frame, &name, 1, v);
                Ok(())
            }
            Target::Field(f) => self.set_field(host, f, v),
            Target::None => Ok(()),
        }
    }

    /// Go to List of Records (SCR-D7 R7 to R10): the records of the list,
    /// parameter 7, in its order, on the layout given, in a new window with
    /// option `0x2_0000`. Some that do not exist: 101. None that does: 401,
    /// the found set is empty; on another layout nothing changes.
    fn go_to_list(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<Flow, u32> {
        let layout = self.layout_dest(host, frame, &list_layout(s))?;
        let (_, table) = crate::layout_table(host.db(), layout).ok_or(error::LAYOUT_MISSING)?;
        let table = table.id;
        // 🔸 The code (SEC-02 §4), as Go to Layout.
        let stays = layout == host.window().layout;
        if !stays && host.db().layout_access(layout) == fmp12::security::NO_ACCESS {
            return Err(engine::PRIVILEGES);
        }
        let window = s.options & crate::steps::bit::NEW_WINDOW != 0;
        if !window {
            self.commit(host)?;
        }
        let list = match s.raw_params.calc(7) {
            Some(c) => self.eval(host, frame, &c)?.to_text(),
            None => String::new(),
        };
        let (ranges, mut missing) = record_list(host.db(), &list);
        let records = host.db().table(table).map_or(&[][..], |t| &t.records);
        let at: BTreeMap<u64, usize> = (records.iter().enumerate())
            .map(|(i, r)| (u64::from(r.id), i))
            .collect();
        let mut listed = HashSet::new();
        let mut found: Vec<usize> = Vec::new();
        for (from, to) in ranges {
            let mut there = 0;
            for (_, &i) in at.range(from..=to) {
                there += 1;
                if listed.insert(i) {
                    found.push(i);
                }
            }
            missing |= to - from >= there;
        }
        if found.is_empty() && (window || !stays) {
            return Err(error::NO_MATCH);
        }
        match window {
            true => {
                self.new_window(host, frame, s, Some(layout))?;
            }
            false => self.enter_layout(host, layout)?,
        }
        let w = host.window();
        let current = w.record();
        w.mode = Mode::Browse;
        w.current = (found.iter().position(|r| Some(*r) == current)).unwrap_or(0);
        w.found = found.into();
        w.sorted = false;
        w.sort.clear();
        match (w.found.is_empty(), missing) {
            (true, _) => Err(error::NO_MATCH),
            (false, true) => Err(error::RECORD_MISSING),
            _ => Ok(Flow::Next),
        }
    }
}

/// The layout Go to List of Records goes to (SCR-D7 R7).
pub(crate) fn list_layout(s: &Step) -> LayoutDest {
    match (s.arg, s.raw_params.calc(5)) {
        (3, Some(c)) => LayoutDest::NameByCalc(c),
        (4, Some(c)) => LayoutDest::NumberByCalc(c),
        (3 | 4, None) => LayoutDest::Layout(0),
        (5, _) => s
            .inline_id()
            .map_or(LayoutDest::Current, LayoutDest::Layout),
        _ => LayoutDest::Current,
    }
}

/// The record ids of a list, both ends of each range included, and whether
/// a value of it can be no record's (SCR-D7 R8): a JSON array, or a text
/// of one id or range (`3-5`) per line.
fn record_list(db: &Database, list: &str) -> (Vec<(u64, u64)>, bool) {
    let mut ranges = Vec::new();
    let mut missing = false;
    if let Ok(serde_json::Value::Array(values)) = serde_json::from_str(list) {
        let id = |s: &str| s.trim().parse::<u64>().ok();
        for v in values {
            let inside = v.is_object();
            let v = match &v {
                serde_json::Value::Object(o) => match o.get("recordId") {
                    Some(v) => v,
                    None => continue,
                },
                v => v,
            };
            // 🔸 A text that is no number nor range: a missing record.
            let range = match (v.as_u64(), v.as_str()) {
                (Some(n), _) => Some((n, n)),
                (_, Some(s)) => match s.split_once('-') {
                    Some((a, b)) if !inside => id(a).zip(id(b)),
                    _ => id(s).map(|n| (n, n)),
                },
                _ => None,
            };
            missing |= range.is_none();
            ranges.extend(range);
        }
    } else {
        // One return at the end is no line of its own.
        let text = list.replace("\r\n", "\r").replace('\n', "\r");
        let text = text.strip_suffix('\r').unwrap_or(&text);
        let number = |s: &str| crate::number(db, &Value::text(s)).map(|n| n.abs() as u64);
        for v in text.split('\r').filter(|_| !text.is_empty()) {
            let range = match v.split_once('-') {
                // 🔸 `1--5` adds nothing.
                Some((_, b)) if b.trim_start().starts_with('-') => continue,
                // A side without a digit is 0: 🔸 `-5` is 0 to 5.
                Some((a, b)) if v.contains(|c: char| c.is_ascii_digit()) => {
                    let b = b.replace('-', "");
                    Some((number(a).unwrap_or(0), number(&b).unwrap_or(0)))
                }
                Some(_) => None,
                None => number(v).map(|n| (n, n)),
            };
            missing |= range.is_none();
            ranges.extend(range);
        }
    }
    // Written backwards, a range has no record.
    ranges.retain(|r| r.0 <= r.1);
    (ranges, missing)
}

impl Engine {
    /// Open File on data source `id` (SCH-05 §2.4): its path lines from
    /// the file's folder, a variable read now, through
    /// `fmstore::runtime::resolve_paths`; none found 100, an empty
    /// variable 802, a missing source 100. The file joins `DatabaseNames`
    /// once; without « masqué » (`hidden`) the host opens its window too
    /// ([`UiRequest::ShowFile`], SCH-05 v1.2 X10).
    pub(crate) fn open_source(
        &mut self,
        host: &mut dyn Host,
        frame: &Frame,
        id: u32,
        hidden: bool,
    ) -> Result<Flow, u32> {
        let lines = self.more.sources.get(&id).cloned().unwrap_or_default();
        let dir = host.database_folder().unwrap_or_default();
        let globals = &self.session.globals;
        let var = |n: &str| variable(globals, frame, n).to_text();
        let path = fmstore::runtime::resolve_paths(&dir, &lines, &var, &fmstore::runtime::RealFs)
            .map_err(u32::from)?;
        let own = dir.join(format!("{}.fmp12", host.window().host.file_name));
        let mut open = self.more.open_sources.iter().map(|(_, p)| p);
        let same = |p: &std::path::PathBuf| fmstore::session::same_file(p, &path);
        if !same(&own) && !open.any(same) {
            self.more.open_sources.push((id, path.clone()));
        }
        if hidden {
            return Ok(Flow::Next);
        }
        ui_done(UiRequest::ShowFile { path })
    }
}

/// The paths of `p`, a step's stored path (SCR-D1 R21 to R25). A `$` at its
/// start or after `/`, `:` or a line break begins a variable, whose name
/// goes to the next of these; `$v[2]` is its repetition 2. An unknown one
/// stays as it is. Several lines are several paths. 🔸 A value's own prefix
/// wins over the one before it.
pub(crate) fn expand(globals: &Vars, frame: &Frame, p: &str) -> Vec<String> {
    const ENDS: [char; 4] = ['/', ':', '\r', '\n'];
    let paths = |p: &str| crate::files::candidates(p).map(String::from).collect();
    if !p.contains('$') {
        return paths(p);
    }
    let mut out = String::new();
    for piece in p.split_inclusive(ENDS) {
        let name = piece.trim_end_matches(ENDS);
        let (var, rep) = (name.strip_suffix(']').and_then(|n| n.rsplit_once('[')))
            .and_then(|(n, rep)| Some((n, rep.parse().ok()?)))
            .unwrap_or((name, 1));
        let value = (name.starts_with('$'))
            .then(|| callstack::variable(globals, Some(&frame.locals), var, rep))
            .flatten();
        match value {
            Some(v) => out += &v.to_text(),
            None => out += name,
        }
        out += &piece[name.len()..];
    }
    let Some((kind, _)) = crate::files::prefixed(p) else {
        return paths(&out);
    };
    let rest: Vec<String> = paths(&out[kind.len() + 1..]);
    if rest.is_empty() {
        return vec![format!("{kind}:")];
    }
    let line = |l: String| match crate::files::prefixed(&l) {
        Some(_) => l,
        None => format!("{kind}:{l}"),
    };
    rest.into_iter().map(line).collect()
}

/// A variable's value (`$local` in the frame, `$$global` in the engine).
pub(crate) fn variable(globals: &Vars, frame: &Frame, name: &str) -> Value {
    callstack::variable(globals, Some(&frame.locals), name, 1)
        .cloned()
        .unwrap_or_else(Value::empty)
}

fn ui_done(r: UiRequest) -> Result<Flow, u32> {
    Ok(Flow::Suspend(Suspend::Ui(r), Pending::Ui(UiPending::Done)))
}
