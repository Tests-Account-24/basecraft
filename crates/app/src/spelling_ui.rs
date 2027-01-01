//! LOC-03 in the app: Edit › Spelling (*Orthographe*), File › File
//! Options › Spelling, and questionable words underlined while typing.
//!
//! - The main dictionary is a word list chosen at run time (Select
//!   Dictionaries, kept in the preferences); BaseCraft ships none. Until one
//!   is chosen, a Mac's own spelling checker stands in for it 🔸. Elsewhere
//!   only the user dictionary is consulted, the dialogs say so, and no word
//!   is underlined.
//! - The user dictionary is `User.upr` in BaseCraft's own settings folder
//!   (`prefs::dir`), or the `.upr` file chosen or created in Select
//!   Dictionaries. *Enregistrer* and the User Dictionary dialog's OK write
//!   it at once (FileMaker waits for quit). One that cannot be read is
//!   never written over.
//! - The check walks the text fields (normal, Text) of the current record,
//!   of the found set, or the selection of the field being edited; the
//!   replacements are written into the records on *Fin*, dropped on
//!   *Annuler*.
//! - The User Dictionary dialog's *Importer…* / *Exporter…* (LOC-03 v1.1
//!   §2.5.1): a Windows-1252 word list, merged into the dialog's list and
//!   written to the `.upr` on OK; « Importation terminée. » /
//!   « Exportation terminée. ».
//! - Check Layout… (v1.4 §2.1.3) changes the text objects of the layout
//!   at once, *Annuler* included ([`crate::design::Designer::replace_word`]).

use std::cell::RefCell;
use std::ops::Range;

use eframe::egui;
use fmstore::spelling::{
    Dictionary, DictionaryMode, SpellCheck, SpellReport, SpellSession, UserDictionary, WordList,
    check, occurrences, without_placeholders,
};

use eframe::egui::Color32;

use crate::{App, i18n, prefs, wpf};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The dictionaries and the session of the spell checker (one per run).
#[derive(Default)]
struct Dicts {
    /// `None`: not loaded yet; `Some(None)`: no main dictionary.
    main: Option<Option<Box<dyn Dictionary>>>,
    user: Option<UserDictionary>,
    /// Why the user dictionary's file could not be read (`user` holds what
    /// was read of it before).
    user_error: Option<String>,
    /// The last word suggestions were asked for (an open context menu asks
    /// again each frame), and them.
    suggested: Option<(String, Vec<String>)>,
    session: SpellSession,
}

impl Dicts {
    fn load_user(&mut self) {
        let r = match user_path() {
            None => Ok(UserDictionary::default()),
            Some(p) => match std::fs::read(&p) {
                Ok(b) => UserDictionary::parse(&b).map_err(|e| e.to_string()),
                // BaseCraft's own is made with its first word. One chosen
                // is somewhere: its disk may only be away.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && Some(p) == own_user() => {
                    Ok(self.user.take().unwrap_or_default())
                }
                Err(e) => Err(e.to_string()),
            },
        };
        self.user_error = r.as_ref().err().map(|e| unreadable_user(e));
        match r {
            Ok(u) => self.user = Some(u),
            Err(_) => _ = self.user.get_or_insert_default(),
        }
    }

    /// The user dictionary to add to: its file is read again (FileMaker or
    /// another BaseCraft may have added words), and refused if it cannot
    /// be, so that nothing in it is lost.
    fn user_mut(&mut self) -> Result<&mut UserDictionary, String> {
        if user_path().is_some() {
            self.load_user();
        }
        match &self.user_error {
            Some(e) => Err(e.clone()),
            None => Ok(self.user.get_or_insert_default()),
        }
    }
}

fn unreadable_user(e: &str) -> String {
    let s = l(
        "Dictionnaire utilisateur illisible",
        "User dictionary unreadable",
    );
    format!("{s} ({e})")
}

thread_local! {
    static DICTS: RefCell<Dicts> = RefCell::default();
    /// The open file's « underline questionable words » option, for the
    /// field being drawn (set each frame by [`App::spell_frame`]).
    static UNDERLINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The preference naming another user dictionary (LOC-03 §2.4's `User
/// Dictionary`): a full path.
const USER_DICTIONARY: &str = "user_dictionary";

/// The user dictionary until another is chosen.
fn own_user() -> Option<std::path::PathBuf> {
    prefs::dir().map(|d| d.join("User.upr"))
}

fn user_path() -> Option<std::path::PathBuf> {
    match prefs::get().value(USER_DICTIONARY) {
        "" => own_user(),
        p => Some(p.into()),
    }
}

/// The word list at `p`; `None` when it cannot be read or is not one.
fn read_main(p: &str) -> Option<WordList> {
    WordList::from_bytes(&std::fs::read(p).ok()?)
}

/// *Sélectionner...*: `p` if it is a user dictionary.
#[cfg(not(target_arch = "wasm32"))]
fn select_user(p: &std::path::Path) -> Result<String, String> {
    let b = std::fs::read(p).map_err(|e| unreadable_user(&e.to_string()))?;
    UserDictionary::parse(&b).map_err(|e| unreadable_user(&e.to_string()))?;
    Ok(p.to_string_lossy().into_owned())
}

/// *Créer...*: an empty user dictionary at `p` (LOC-03 S09).
#[cfg(not(target_arch = "wasm32"))]
fn create_user(p: &std::path::Path) -> Result<String, String> {
    let b = UserDictionary::default().to_bytes();
    fmstore::session::write_atomic(p, &b).map_err(|e| e.to_string())?;
    Ok(p.to_string_lossy().into_owned())
}

fn with<T>(f: impl FnOnce(&mut Dicts) -> T) -> T {
    DICTS.with(|d| {
        let mut d = d.borrow_mut();
        if d.main.is_none() {
            d.main = Some(main_dictionary(&prefs::get().dictionary, computer));
            d.suggested = None;
        }
        if d.user.is_none() {
            d.load_user();
        }
        f(&mut d)
    })
}

/// The word list at `path`, which then counts alone. Until one is chosen, the
/// computer's own dictionary.
fn main_dictionary(
    path: &str,
    own: fn() -> Option<Box<dyn Dictionary>>,
) -> Option<Box<dyn Dictionary>> {
    if path.is_empty() {
        return own();
    }
    Some(Box::new(read_main(path)?))
}

/// The computer's own dictionary: a Mac has one. The tests do without it.
fn computer() -> Option<Box<dyn Dictionary>> {
    #[cfg(target_os = "macos")]
    if !cfg!(test) {
        return Some(Box::new(crate::mac::Spelling::new()));
    }
    None
}

/// Sets the main dictionary (Select Dictionaries, tests).
#[cfg(test)]
pub(crate) fn set_main(main: Option<WordList>) {
    let main = main.map(|m| Box::new(m) as Box<dyn Dictionary>);
    DICTS.with(|d| {
        let mut d = d.borrow_mut();
        (d.main, d.suggested) = (Some(main), None);
    });
}

fn has_main() -> bool {
    with(|d| d.main.as_ref().is_some_and(|m| m.is_some()))
}

fn save_user(u: &UserDictionary) -> Result<(), String> {
    match user_path() {
        Some(p) => {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            fmstore::session::write_atomic(&p, &u.to_bytes()).map_err(|e| e.to_string())
        }
        None => Ok(()),
    }
}

/// The dictionaries' check of `text`.
fn report(text: &str, d: &Dicts) -> SpellReport {
    let empty = WordList::default();
    let main = d.main.as_ref().and_then(|m| m.as_deref()).unwrap_or(&empty);
    let user = d.user.as_ref().and_then(|u| d.session.mode.user(u));
    check(text, main, user, &d.session.ignored)
}

/// The words of `text` none of the dictionaries know.
pub(crate) fn questionable(text: &str) -> Vec<Range<usize>> {
    with(|d| {
        report(text, d)
            .questionable
            .into_iter()
            .map(|q| q.range)
            .collect()
    })
}

/// APP-10's *Ignorer tout* for `word`: as the dialog's, for the session.
pub(crate) fn ignore_word(word: &str) {
    with(|d| SpellCheck::new(report(word, d)).ignore_all(&mut d.session));
}

/// APP-10's *Enregistrer* for `word`: as the dialog's, into the user
/// dictionary, written at once.
pub(crate) fn learn_word(word: &str) -> Result<(), String> {
    with(|d| {
        let mut walk = SpellCheck::new(report(word, d));
        let u = d.user_mut()?;
        walk.save(u).map_err(|e| e.to_string())?;
        save_user(u)
    })
}

/// Whether questionable words are underlined: not without a main dictionary,
/// which would leave every word questionable.
pub fn underline_on() -> bool {
    UNDERLINE.with(|u| u.get()) && has_main()
}

/// A layouter for a field's editor: the field's font and colour, the
/// questionable words underlined in red.
pub fn layouter(
    font: egui::FontId,
    color: egui::Color32,
    halign: egui::Align,
) -> impl FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley> {
    move |ui, buf, _| {
        let text = buf.as_str();
        let line = ui.fonts_mut(|f| f.row_height(&font)) + ui.spacing().extra_text_line_spacing;
        let fmt = |bad: bool| egui::TextFormat {
            font_id: font.clone(),
            color,
            line_height: Some(line),
            underline: if bad {
                egui::Stroke::new(1.0, egui::Color32::RED)
            } else {
                egui::Stroke::NONE
            },
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob {
            halign,
            keep_trailing_whitespace: true,
            ..Default::default()
        };
        let mut at = 0;
        for r in questionable(text) {
            job.append(&text[at..r.start], 0.0, fmt(false));
            job.append(&text[r.clone()], 0.0, fmt(true));
            at = r.end;
        }
        job.append(&text[at..], 0.0, fmt(false));
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

/// Part of a field value being checked.
#[derive(Clone, Debug)]
struct Seg {
    table: u32,
    record: usize,
    /// Its id: another record may be at that index when *Fin* writes.
    id: Option<u32>,
    key: u32,
    /// Byte range in the stored value.
    value: Range<usize>,
    /// Where it starts in the checked text.
    at: usize,
}

/// (table, record, key, value, its style runs).
type Change = (u32, usize, u32, String, Option<engine::Styled>);

/// The *Orthographe* dialog.
pub struct Check {
    segs: Vec<Seg>,
    text: String,
    pub(crate) walk: SpellCheck,
    /// *Mot :*.
    word: String,
    suggestions: Vec<String>,
    /// The questionable word the box was filled from.
    shown: Option<usize>,
    /// The suggestion selected (the first, as the word is shown).
    pick: Option<usize>,
    /// Replacements in `text`, made on *Fin*; Check Layout's at once.
    reps: Vec<(Range<usize>, String)>,
    /// Check Layout: how many of `reps` are made, and the text object of
    /// the last stop.
    made: usize,
    stop: Option<u64>,
    error: Option<String>,
}

#[derive(Default)]
pub struct State {
    pub check: Option<Check>,
    /// Select Dictionaries: the word list path being chosen, the mode and
    /// the user dictionary's path.
    dicts: Option<(String, DictionaryMode, String)>,
    /// Edit User Dictionary: the box, the list being edited and the list
    /// as it was opened.
    user: Option<(String, UserDictionary, UserDictionary)>,
    /// « Exportation terminée. » / « Importation terminée. » over it.
    notice: Option<&'static str>,
    /// File Options › Spelling: underline.
    options: Option<bool>,
    /// File Options' tab.
    options_tab: usize,
    /// File Options › Open: the file's "Log in using" as read, and whether
    /// *Connexion via* is ticked (it can be unticked, SEC-01 v1.7 §2.2).
    auto_login: Option<(String, String)>,
    login_on: bool,
    /// File Options: key `02 18` as read (APP-02; `None`: absent or not
    /// read, only the underline is written then).
    file_opts: Option<fmstore::file_options::FileOptions>,
    /// File Options: the layouts and scripts to pick from (id, name).
    pick: (Ids, Ids),
    /// The open file's underline option (read once).
    underline: Option<bool>,
}

/// (id, name) pairs.
type Ids = Vec<(u32, String)>;

/// What Edit › Spelling checks.
#[derive(Clone, Copy, Debug)]
pub enum Scope {
    Selection,
    /// Correct Word…: the word at the insertion point or selection.
    Word,
    Record,
    FoundSet,
    /// LOC-03 v1.2 §2.1.1: Check Layout…, the text objects of the layout
    /// being edited.
    Layout,
}

/// The table of the segments [`Scope::Layout`] checks: none (no record
/// value to write back).
const NO_TABLE: u32 = u32::MAX;

fn suggest(word: &str) -> Vec<String> {
    with(|d| {
        if let Some((_, found)) = d.suggested.as_ref().filter(|x| x.0 == word) {
            return found.clone();
        }
        let main = d.main.as_ref().and_then(|m| m.as_deref());
        let found = main.map_or(Vec::new(), |m| m.suggest(word));
        d.suggested = Some((word.to_string(), found.clone()));
        found
    })
}

impl Check {
    fn new(
        db: Option<&engine::Database>,
        sources: Vec<(u32, usize, u32, Range<usize>, String)>,
    ) -> Self {
        let mut text = String::new();
        let mut checked = String::new();
        let mut segs = Vec::new();
        for (table, record, key, value, s) in sources {
            let rec = db.and_then(|d| d.table(table)?.records.get(record));
            segs.push(Seg {
                table,
                record,
                id: rec.map(|x| x.id),
                key,
                value,
                at: text.len(),
            });
            text.push_str(&s);
            text.push('\n');
            if table == NO_TABLE {
                checked.push_str(&without_placeholders(&s));
            } else {
                checked.push_str(&s);
            }
            checked.push('\n');
        }
        let report = with(|d| report(&checked, d));
        let mut c = Check {
            segs,
            text,
            walk: SpellCheck::new(report),
            word: String::new(),
            suggestions: Vec::new(),
            shown: None,
            pick: None,
            reps: Vec::new(),
            made: 0,
            stop: None,
            error: with(|d| d.user_error.clone()),
        };
        c.refresh();
        c
    }

    /// Fills *Mot :* and the suggestions when the current word changed.
    fn refresh(&mut self) {
        let cur = self.walk.current().map(|q| q.range.start);
        if cur != self.shown {
            self.shown = cur;
            self.word = self
                .walk
                .current()
                .map_or(String::new(), |q| q.word.clone());
            self.suggestions = suggest(&self.word);
            self.pick = (!self.suggestions.is_empty()).then_some(0);
        }
    }

    /// The text of the word's line before and after `word` (30 characters
    /// at most each), for the context strip.
    fn context(&self, word: Range<usize>) -> (String, String) {
        let line_start = self.text[..word.start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = self.text[word.end..]
            .find('\n')
            .map_or(self.text.len(), |i| word.end + i);
        // Check Layout's replacements are made already.
        let now = |s: &str| {
            let mut s = s.to_string();
            for (r, new) in &self.reps[..self.made] {
                for at in occurrences(&s, &self.text[r.clone()]).into_iter().rev() {
                    s.replace_range(at, new);
                }
            }
            s
        };
        let before: Vec<char> = now(&self.text[line_start..word.start]).chars().collect();
        let before: String = before[before.len().saturating_sub(30)..].iter().collect();
        let after = now(&self.text[word.end..line_end]);
        let after: String = after.chars().take(30).collect();
        (before, after)
    }

    /// Whether this is Check Layout….
    fn layout(&self) -> bool {
        self.segs.first().is_some_and(|s| s.table == NO_TABLE)
    }

    /// Check Layout (v1.4 §2.1.3): what was just replaced goes into the
    /// text objects, and the one stopped on is fitted to its text. True
    /// when the layout may have changed.
    fn apply_to_layout(&mut self, ds: &mut crate::design::Designer, doc: &crate::Doc) -> bool {
        if !self.layout() {
            return false;
        }
        let from = self.made;
        for (r, new) in &self.reps[from..] {
            self.error = (!ds.replace_word(doc, &self.text[r.clone()], new)).then(|| {
                l(
                    "Un objet n'a pas été modifié (verrouillé ?).",
                    "An object was not changed (locked?).",
                )
                .to_string()
            });
        }
        self.made = self.reps.len();
        let stop = self.walk.current().and_then(|q| {
            let i = self.segs.partition_point(|s| s.at <= q.range.start);
            Some(self.segs.get(i.checked_sub(1)?)?.record as u64)
        });
        let moved = stop != self.stop;
        self.stop = stop;
        if let Some(id) = stop.filter(|_| moved) {
            ds.spelling_stop(doc, id);
        }
        moved || self.made > from
    }

    fn replace(&mut self) {
        let q = if self.layout() {
            self.walk.replace_all()
        } else {
            self.walk.replace()
        };
        if let Some(q) = q {
            self.reps.push((q.range, self.word.clone()));
        }
        self.refresh();
    }

    fn ignore_all(&mut self) {
        with(|d| self.walk.ignore_all(&mut d.session));
        self.error = None;
        self.refresh();
    }

    fn save(&mut self) {
        let r = with(|d| {
            let u = d.user_mut()?;
            self.walk.save(u).map_err(|e| e.to_string())?;
            save_user(u)
        });
        self.error = r.err();
        self.refresh();
    }

    /// The new values of the fields that changed: (table, record, key,
    /// value, its style runs).
    fn changes(&self, db: &engine::Database) -> Vec<Change> {
        let mut out = Vec::new();
        for (i, s) in self.segs.iter().enumerate() {
            let end = self.segs.get(i + 1).map_or(self.text.len(), |n| n.at);
            let mut reps: Vec<_> = self
                .reps
                .iter()
                .filter(|(r, _)| r.start >= s.at && r.end < end)
                .collect();
            if reps.is_empty() || s.table == NO_TABLE {
                continue;
            }
            // Not a record deleted since, nor a value changed since: the
            // places of the words are those of the text that was checked.
            let record =
                s.id.and_then(|id| crate::records::index_of(db, s.table, id));
            let Some((r, old)) = record.and_then(|r| Some((r, db.table(s.table)?.raw(r, s.key)?)))
            else {
                continue;
            };
            if old.get(s.value.clone()) != self.text.get(s.at..end - 1) {
                continue;
            }
            let mut v = old.clone();
            let mut styled = db.table(s.table).and_then(|t| t.styled(r, s.key));
            reps.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
            for (at, w) in reps {
                let from = s.value.start + at.start - s.at;
                let at = from..from + at.len();
                // APP-11: each word takes the style of the one it replaces.
                if let Some(st) = &mut styled {
                    let a = v[..from].chars().count();
                    let b = a + v[at.clone()].chars().count();
                    st.splice(a..b, w.chars().count());
                }
                v.replace_range(at, w);
            }
            if let Some(st) = &mut styled {
                st.text.clone_from(&v);
            }
            out.push((s.table, r, s.key, v, styled));
        }
        out
    }
}

impl App {
    /// Each frame: the file's underline option, for the fields drawn.
    pub(crate) fn spell_frame(&mut self) {
        let on = match (self.spell.underline, self.doc.as_ref()) {
            (Some(on), _) => on,
            (None, Some(d)) => {
                let on = fmstore::file_options::read_underline_questionable(d.file.bytes())
                    .ok()
                    .flatten()
                    .unwrap_or(false);
                self.spell.underline = Some(on);
                on
            }
            (None, None) => false,
        };
        UNDERLINE.with(|u| u.set(on));
    }

    /// The text fields of record `r` of table `t`: (table, record, key,
    /// whole value range, value).
    fn spell_record(&self, t: u32, r: usize) -> Vec<(u32, usize, u32, Range<usize>, String)> {
        let Some(db) = self.doc.as_ref().map(|d| &d.db) else {
            return Vec::new();
        };
        let Some(tbl) = db.table(t) else {
            return Vec::new();
        };
        tbl.fields
            .iter()
            .filter(|f| {
                f.kind == fmp12::schema::FieldKind::Normal
                    && db.can_see(t, r, f.id)
                    && f.data_type == fmp12::schema::DataType::Text
            })
            .flat_map(|f| {
                let reps = 1..=u32::from(f.def.max_repetitions()).max(1);
                reps.map(|n| engine::rep_key(f.id, n))
            })
            .filter_map(|key| {
                let v = tbl.raw(r, key)?;
                Some((t, r, key, 0..v.len(), v.clone()))
            })
            .collect()
    }

    /// Edit › Spelling › Check Selection / Record / All: the dialog.
    pub(crate) fn open_spelling(&mut self, scope: Scope) {
        if !self.commit_then(move |a| a.open_spelling(scope)) {
            return;
        }
        let sources = match scope {
            Scope::Selection | Scope::Word => match self.field_text(matches!(scope, Scope::Word)) {
                Some((t, r, key, range, v)) => {
                    vec![(t, r, key, range.clone(), v[range].to_string())]
                }
                None => return,
            },
            Scope::Record => match (self.table(), self.current_record()) {
                (Some(t), Some(r)) => self.spell_record(t, r),
                _ => Vec::new(),
            },
            // LOC-03 v1.4 §2.1.3: the text objects in object order (the
            // order they were made), as Layout mode shows them.
            Scope::Layout => match (self.designer.as_mut(), self.doc.as_ref()) {
                (Some(ds), Some(d)) => {
                    let to = (ds.layout.table_occurrence & 0xFFF) as u32;
                    ds.start_spelling()
                        .into_iter()
                        .map(|(id, t)| {
                            let t = d.db.merge_names(&t, to);
                            (NO_TABLE, id as usize, 0, 0..t.len(), t.replace('\r', "\n"))
                        })
                        .collect()
                }
                _ => return,
            },
            Scope::FoundSet => match self.occ().zip(self.table()) {
                Some((o, t)) => self
                    .found(o)
                    .clone()
                    .into_iter()
                    .flat_map(|r| self.spell_record(t, r))
                    .collect(),
                None => Vec::new(),
            },
        };
        self.spell.check = Some(Check::new(self.doc.as_ref().map(|d| &d.db), sources));
    }

    /// Check Selection from a script (SCR-12): characters `chars` of
    /// field `key` of record `r` of table `t`.
    pub(crate) fn open_spelling_range(&mut self, t: u32, r: usize, key: u32, chars: Range<usize>) {
        let again = chars.clone();
        if !self.commit_then(move |a| a.open_spelling_range(t, r, key, again)) {
            return;
        }
        let Some(v) = self
            .doc
            .as_ref()
            .and_then(|d| d.db.table(t)?.raw(r, key).cloned())
        else {
            return;
        };
        let byte = |c: usize| v.char_indices().nth(c).map_or(v.len(), |(b, _)| b);
        let range = byte(chars.start)..byte(chars.end);
        let text = v[range.clone()].to_string();
        let db = self.doc.as_ref().map(|d| &d.db);
        self.spell.check = Some(Check::new(db, vec![(t, r, key, range, text)]));
    }

    /// Whether the dialog of a spelling step is open: its script waits
    /// (SCR-D6 R20, SPL-D1 R17). So does it while an alert asks about the
    /// record the check leaves first.
    pub(crate) fn spelling_step_open(&self, d: script::AppDialog) -> bool {
        use script::AppDialog as D;
        match d {
            D::CheckSelection { .. } | D::CheckRecord | D::CheckFoundSet | D::CorrectWord => {
                self.spell.check.is_some() || self.asking()
            }
            D::SelectDictionaries => self.spell.dicts.is_some(),
            D::UserDictionary => self.spell.user.is_some(),
            D::SpellingOptions => self.spell.options.is_some(),
            _ => false,
        }
    }

    /// The field being edited: (table, record, key, byte range, value)
    /// of its selection (not empty), or with `word` of the word at its
    /// insertion point or selection (`fmstore::spelling::word_at`).
    pub(crate) fn field_text(&self, word: bool) -> Option<(u32, usize, u32, Range<usize>, String)> {
        let (t, r, key) = self.menu_state.field?.record?;
        let sel = self
            .menu_state
            .selection
            .filter(|s| word || !s.is_empty())?;
        let [a, b] = sel.sorted_cursors().map(|c| c.index.0);
        let v = self.doc.as_ref()?.db.table(t)?.raw(r, key)?.clone();
        let byte = |c: usize| v.char_indices().nth(c).map_or(v.len(), |(b, _)| b);
        let mut range = byte(a)..byte(b);
        if word {
            range = fmstore::spelling::word_at(&v, range)?;
        }
        Some((t, r, key, range, v))
    }

    /// APP-10: in the selection of the field being edited, the first word
    /// no dictionary knows: its characters in the field, the word, and the
    /// main dictionary's suggestions. None without a main dictionary: that
    /// would be every word.
    pub(crate) fn selection_word(&self) -> Option<(Range<usize>, String, Vec<String>)> {
        if !has_main() {
            return None;
        }
        let (t, r, key) = self.menu_state.field?.record?;
        let sel = self.menu_state.selection.filter(|s| !s.is_empty())?;
        let [a, b] = sel.sorted_cursors().map(|c| c.index.0);
        let v = self.doc.as_ref()?.db.table(t)?.raw(r, key)?;
        let text: String = v.chars().skip(a).take(b - a).collect();
        let q = questionable(&text).into_iter().next()?;
        let word = text[q.clone()].to_string();
        let start = a + text[..q.start].chars().count();
        let suggestions = suggest(&word);
        Some((start..start + word.chars().count(), word, suggestions))
    }

    /// APP-10: suggestion `w` in place of that word.
    pub(crate) fn spell_pick(&mut self, ctx: &egui::Context, w: &str) {
        let (Some(f), Some((at, _, _))) = (self.menu_state.field, self.selection_word()) else {
            return;
        };
        use egui::text::{CCursor, CCursorRange};
        let mut st = egui::TextEdit::load_state(ctx, f.id).unwrap_or_default();
        let range = CCursorRange::two(CCursor::new(at.start), CCursor::new(at.end));
        st.cursor.set_char_range(Some(range));
        st.store(ctx, f.id);
        self.insert_text(ctx, f, w);
    }

    /// Edit › Spelling › Select Dictionaries…
    pub(crate) fn open_dictionaries(&mut self) {
        let mode = with(|d| d.session.mode);
        let user = user_path().map_or(String::new(), |p| p.to_string_lossy().into_owned());
        self.spell.dicts = Some((prefs::get().dictionary, mode, user));
    }

    /// Edit › Spelling › Edit User Dictionary…
    pub(crate) fn open_user_dictionary(&mut self) {
        match with(|d| d.user_mut().cloned()) {
            Ok(u) => self.spell.user = Some((String::new(), u.clone(), u)),
            Err(e) => self.error = Some(e),
        }
    }

    /// File › File Options… (its Spelling tab).
    pub(crate) fn open_file_options(&mut self) {
        if self.remote_refuses(l("Options de fichier", "File Options")) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        let on = fmstore::file_options::read_underline_questionable(d.file.bytes())
            .ok()
            .flatten()
            .unwrap_or(false);
        self.spell.options = Some(on);
        self.spell.options_tab = 0;
        self.spell.auto_login = fmp12::security::Security::load(&d.file)
            .ok()
            .and_then(|s| s.auto_login);
        self.spell.login_on = self.spell.auto_login.is_some();
        self.spell.file_opts = fmp12::triggers::file_options(d.file.bytes()).ok().flatten();
        let layouts = d.layouts.iter().map(|l| (l.id, l.name.clone())).collect();
        let scripts = fmp12::scripts::scripts(&d.file)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| !s.is_folder() && !s.is_separator())
            .map(|s| (s.id, s.name))
            .collect();
        self.spell.pick = (layouts, scripts);
    }

    /// Spelling Options (step 107): File Options on its Spelling tab
    /// (LOC-03 §2.1: the options live there).
    pub(crate) fn open_spelling_options(&mut self) {
        self.open_file_options();
        self.spell.options_tab = 3;
    }

    /// The spelling dialogs while open.
    pub(crate) fn spelling_dialogs(&mut self, ctx: &egui::Context) {
        self.check_dialog(ctx);
        self.dictionaries_dialog(ctx);
        self.user_dictionary_dialog(ctx);
        self.file_options_dialog(ctx);
    }

    /// « Orthographe » at VIS-66's rectangles, a 336 × 246 px WPF dialog:
    /// the word, the suggestions (the first selected), five buttons, the
    /// status and counters, the word in its context underlined in red.
    fn check_dialog(&mut self, ctx: &egui::Context) {
        use wpf::{INK, at};
        let Some(c) = self.spell.check.as_mut() else {
            return;
        };
        let mut close = None;
        let main = has_main();
        let title = l("Orthographe", "Spelling");
        let shut = wpf::dialog(ctx, "spelling", title, [336.0, 246.0], |ui| {
            let o = wpf::origin(ui);
            let on = !c.walk.finished();
            let mot = l("Mot :", "Word:");
            wpf::text(ui, o, 19.0, 48.0, mot, INK);
            let name = l("Mot", "Word");
            wpf::text_box(ui, at(o, [50.0, 45.0, 180.0, 22.0]), &mut c.word, name, on);
            let list = at(o, [50.0, 70.0, 180.0, 104.0]);
            wpf::list_box(ui, list, crate::chrome::rgb(0x828790));
            if !main {
                // BaseCraft ships no main dictionary: no suggestions.
                let r = list.shrink(4.0);
                wpf::para(ui, r, no_main());
            }
            // Five rows of 20 px, the others by scrolling.
            let rows = at(o, [52.0, 72.0, 176.0, 100.0]);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rows));
            child.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .id_salt(("spell_sug_list", c.shown))
                .show(&mut child, |ui| {
                    for (i, s) in c.suggestions.clone().into_iter().enumerate() {
                        let size = egui::vec2(176.0, 20.0);
                        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        let r = r.with_max_y(r.max.y - 1.0);
                        if c.pick == Some(i) {
                            let p = ui.painter();
                            p.rect_filled(r, 0.0, crate::chrome::rgb(0xEFEFEF));
                            let line = egui::Stroke::new(1.0, crate::chrome::rgb(0xCFCFCF));
                            p.rect_stroke(r, 0.0, line, egui::StrokeKind::Inside);
                        }
                        let row = wpf::row(ui, r, ("spell_sug", i));
                        let cell = r.min + egui::vec2(10.0, 2.0);
                        let cell = egui::Rect::from_min_size(cell, egui::vec2(160.0, 15.0));
                        let cell = wpf::cell(ui, cell, 160.0, &s, wpf::ROW_INK);
                        if row.clicked() || cell.clicked() {
                            c.pick = Some(i);
                            c.word = s;
                        }
                    }
                });
            let b = |y: f32| at(o, [254.0, y, 75.0, 22.0]);
            if wpf::button(ui, b(45.0), l("Remplacer", "Replace"), on, false).clicked() {
                c.replace();
            }
            if wpf::button(ui, b(71.0), l("Vérifier", "Check"), on, false).clicked() {
                c.suggestions = suggest(&c.word);
                c.pick = (!c.suggestions.is_empty()).then_some(0);
            }
            if wpf::button(ui, b(99.0), l("Ignorer tout", "Skip"), on, false).clicked() {
                c.ignore_all();
            }
            if wpf::button(ui, b(125.0), l("Enregistrer", "Learn"), on, false).clicked() {
                c.save();
            }
            // *Annuler* drops the replacements (Check Layout's stay, as
            // on *Fin*); once one is made or the check is over, *Fin*
            // writes them.
            if !on || !c.reps.is_empty() {
                if wpf::button(ui, b(151.0), l("Fin", "Done"), true, true).clicked() {
                    close = Some(true);
                }
            } else if wpf::button(ui, b(151.0), l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
            // Its own text box (26 px; VIS-66 measures 29).
            let label = l("Etat :", "Status:");
            wpf::text(ui, o, 21.0, 182.0, label, INK);
            // After the label (English's is wider than VIS-66's French).
            let x = (21.0 + wpf::width(ui, label) + 4.0).max(53.0);
            let (status, checked, questionable) = if crate::i18n::french() {
                let w = &c.walk;
                (
                    w.status().to_string(),
                    w.checked_text(),
                    w.questionable_text(),
                )
            } else {
                let done = c.walk.finished();
                let status = if done {
                    "Check complete"
                } else {
                    "Questionable word"
                };
                let n = c.walk.words_checked();
                let q = c.walk.questionable_count();
                (
                    status.to_string(),
                    format!("{n} word(s) checked"),
                    format!("{q} Questionable"),
                )
            };
            wpf::text(ui, o, x, 182.0, &status, INK);
            wpf::text(ui, o, 187.0, 182.0, &checked, INK);
            wpf::text(ui, o, 187.0, 196.0, &questionable, INK);
            if let Some(e) = &c.error {
                let r = at(o, [21.0, 212.0, 298.0, 15.0]);
                wpf::cell(ui, r, 298.0, e, egui::Color32::RED);
            }
            // The context: the word in its line, underlined in red.
            let strip = at(o, [10.0, 232.0, 319.0, 20.0]);
            let p = ui.painter();
            p.rect_filled(strip, 0.0, egui::Color32::WHITE);
            let frame = egui::Stroke::new(1.0, crate::chrome::rgb(0xA0A0A0));
            p.rect_stroke(strip, 0.0, frame, egui::StrokeKind::Inside);
            if let Some(q) = c.walk.current() {
                let (before, after) = c.context(q.range.clone());
                let (a, w) = (format!("…{before}"), &c.text[q.range.clone()]);
                let s = format!("{a}{w}{after}…");
                let r = strip.shrink2(egui::vec2(4.0, 2.0));
                wpf::text_in(ui, r, &s, &s, INK);
                let x0 = r.min.x + wpf::width(ui, &a);
                let x1 = x0 + wpf::width(ui, w);
                wavy(ui.painter(), x0, x1, r.min.y + 15.0);
            }
            wpf::region(ui, strip, l("contexte", "context"));
        });
        if shut {
            close = Some(false);
        }
        if let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_ref())
            && c.apply_to_layout(ds, d)
        {
            // The layout is drawn before the dialog.
            ctx.request_repaint();
        }
        match close {
            Some(true) => {
                if let Some(c) = self.spell.check.take()
                    && let Some(d) = self.doc.as_ref()
                {
                    let mut changes = c.changes(&d.db);
                    // 🔸 SCH-03 v1.4 §2.8: a correction is data entry; so
                    // is it where the account may not write.
                    let n = changes.len();
                    changes.retain(|(t, r, key, ..)| {
                        self.modifiable(*t, *r, engine::split_rep_key(*key).0)
                    });
                    if changes.len() < n {
                        crate::editing::refuse(ctx, None);
                    }
                    // Nor in a record open in another window.
                    let rows: Vec<usize> = changes.iter().map(|x| x.1).collect();
                    if let Some(t) = changes.first().map(|x| x.0)
                        && self.any_elsewhere(t, &rows)
                    {
                        let held = self.held_elsewhere(t, &rows);
                        changes.retain(|x| !held.contains(&x.1));
                    }
                    for (t, r, key, v, styled) in changes {
                        let Some(d) = self.doc.as_mut() else { break };
                        // (`set_values` keeps runs that fit the text.)
                        if styled.is_some()
                            && let Some(x) = d.db.table_mut(t, r)
                        {
                            x.set_styled(r, key, styled);
                        }
                        d.db.set_values(t, r, &[(key, v)]);
                        d.db.visit(t, r);
                        self.changed(t);
                    }
                }
            }
            Some(false) => self.spell.check = None,
            None => {}
        }
    }

    /// « Sélectionner des dictionnaires » at VIS-67's rectangles, a 447 ×
    /// 175 px WPF dialog. BaseCraft's main dictionary is a word list
    /// chosen in *Langue du dictionnaire* (its file name; « Autre... »
    /// picks one). *Créer...* makes the file at once; the choices count on OK.
    fn dictionaries_dialog(&mut self, ctx: &egui::Context) {
        use wpf::{INK, at};
        let Some((path, mode, user)) = self.spell.dicts.as_mut() else {
            return;
        };
        let mut close = None;
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut picked = None;
        let title = l("Sélectionner des dictionnaires", "Select Dictionaries");
        let shut = wpf::dialog(ctx, "spell_dicts", title, [447.0, 175.0], |ui| {
            let o = wpf::origin(ui);
            wpf::text(
                ui,
                o,
                16.0,
                45.0,
                l("Langue du dictionnaire :", "Dictionary language:"),
                INK,
            );
            // On a Mac, its own dictionary until a word list is chosen.
            let none = if cfg!(target_os = "macos") {
                l("Celui du Mac", "This Mac's")
            } else {
                l("Aucun", "None")
            };
            let current = std::path::Path::new(path.as_str())
                .file_stem()
                .map_or(none.to_string(), |s| s.to_string_lossy().into_owned());
            let other = l("Autre...", "Other...");
            let items = [
                (0, none, path.is_empty()),
                (1, current.as_str(), !path.is_empty()),
                (2, other, false),
            ];
            let items = if path.is_empty() {
                [items[0], items[2]].to_vec()
            } else {
                items.to_vec()
            };
            let r = at(o, [151.0, 42.0, 151.0, 21.0]);
            match wpf::combo(ui, r, "spell_main", &current, true, &items) {
                Some(0) => path.clear(),
                #[cfg(not(target_arch = "wasm32"))]
                Some(2) => {
                    if let Some(f) = rfd::FileDialog::new()
                        .add_filter(l("Liste de mots", "Word list"), &["txt", "dic", "lst"])
                        .pick_file()
                    {
                        *path = f.to_string_lossy().into_owned();
                    }
                }
                _ => {}
            }
            let g = l("Options de dictionnaire", "Dictionary Options");
            wpf::group(ui, o, [11.0, 73.0, 426.0, 121.0], g, wpf::BG);
            let only = l(
                "Utiliser uniquement le dictionnaire principal",
                "Use main dictionary only",
            );
            let r = at(o, [16.0, 92.0, 250.0, 14.0]);
            if wpf::radio_in(ui, r, only, *mode == DictionaryMode::MainOnly, true) {
                *mode = DictionaryMode::MainOnly;
            }
            let both = l(
                "Utiliser le dictionnaire principal et le dictionnaire utilisateur",
                "Use main and user dictionaries",
            );
            let r = at(o, [16.0, 112.0, 328.0, 14.0]);
            if wpf::radio_in(ui, r, both, *mode == DictionaryMode::MainAndUser, true) {
                *mode = DictionaryMode::MainAndUser;
            }
            let shown = short_path(user);
            let r = at(o, [35.0, 131.0, 393.0, 29.0]);
            wpf::para_named(
                ui,
                r,
                l("chemin du dictionnaire utilisateur", "user dictionary path"),
                &shown,
            );
            let native = cfg!(not(target_arch = "wasm32"));
            let r = at(o, [35.0, 164.0, 85.0, 22.0]);
            let _select = wpf::button(ui, r, l("Sélectionner...", "Select..."), native, false);
            let r = at(o, [126.0, 164.0, 75.0, 22.0]);
            let _create = wpf::button(ui, r, l("Créer...", "Create..."), native, false);
            #[cfg(not(target_arch = "wasm32"))]
            {
                let files = || {
                    let name = l("Dictionnaire utilisateur", "User dictionary");
                    rfd::FileDialog::new().add_filter(name, &["upr"])
                };
                if _select.clicked() {
                    picked = files().pick_file().map(|p| select_user(&p));
                } else if _create.clicked() {
                    picked = files().save_file().map(|p| create_user(&p));
                }
            }
            if wpf::button(ui, at(o, [272.0, 164.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [353.0, 164.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if shut {
            close = Some(false);
        }
        match picked {
            Some(Ok(p)) => *user = p,
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        if close == Some(true)
            && let Some((path, mode, user)) = self.spell.dicts.clone()
        {
            let mut p = prefs::get();
            if p.dictionary != path {
                // The dialog stays open on a file that is not a word list.
                if !path.is_empty() && read_main(&path).is_none() {
                    self.error = Some(format!("{} ({path})", bad_list()));
                    return;
                }
                p.dictionary = path;
                prefs::set(p.clone());
                DICTS.with(|d| d.borrow_mut().main = None);
            }
            if user_path().map_or(String::new(), |p| p.to_string_lossy().into_owned()) != user {
                p.extra.insert(USER_DICTIONARY.into(), user);
                prefs::set(p);
            }
            if user_path().is_some() {
                DICTS.with(|d| d.borrow_mut().user = None);
            }
            with(|d| d.session.mode = mode);
        }
        if close.is_some() {
            self.spell.dicts = None;
        }
    }

    /// « Dictionnaire utilisateur » at VIS-68's rectangles, a 295 × 245 px
    /// WPF dialog: the word and *Ajouter*, the list, *Supprimer*,
    /// *Importer...*, *Exporter...*.
    fn user_dictionary_dialog(&mut self, ctx: &egui::Context) {
        use wpf::{INK, at};
        let Some((word, user, _)) = self.spell.user.as_mut() else {
            return;
        };
        let mut close = None;
        let mut error = None;
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut notice = None;
        let title = l("Dictionnaire utilisateur", "Edit User Dictionary");
        let shut = wpf::dialog(ctx, "spell_user", title, [295.0, 245.0], |ui| {
            let o = wpf::origin(ui);
            let mot = l("Mot", "Word");
            wpf::text(ui, o, 11.0, 41.0, mot, INK);
            if ui
                .data(|d| d.get_temp::<bool>(egui::Id::NULL.with("spell_user_focus")))
                .is_none()
            {
                ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("spell_user_focus"), true));
                wpf::select_all(ui, mot);
            }
            wpf::text_box(ui, at(o, [11.0, 59.0, 196.0, 22.0]), word, mot, true);
            let some = !word.trim().is_empty();
            let r = at(o, [211.0, 59.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Ajouter", "Add"), some, false).clicked() {
                match user.add_word(word.trim()) {
                    Ok(_) => word.clear(),
                    Err(e) => error = Some(e.to_string()),
                }
            }
            wpf::text(
                ui,
                o,
                11.0,
                95.0,
                l("Dictionnaire utilisateur", "User dictionary"),
                INK,
            );
            let list = at(o, [11.0, 113.0, 275.0, 81.0]);
            wpf::list_box(ui, list, crate::chrome::rgb(0x828790));
            wpf::region(ui, list, l("liste du dictionnaire", "dictionary list"));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(1.0)));
            egui::ScrollArea::vertical()
                .id_salt("spell_user_list")
                .show(&mut child, |ui| {
                    for w in user.words() {
                        let (r, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 18.0),
                            egui::Sense::hover(),
                        );
                        if *word == w {
                            ui.painter()
                                .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
                        }
                        let row = wpf::row(ui, r, ("spell_user_row", &w));
                        let cell = wpf::cell(
                            ui,
                            r.translate(egui::vec2(4.0, 2.0)),
                            r.width() - 8.0,
                            &w,
                            wpf::ROW_INK,
                        );
                        if row.clicked() || cell.clicked() {
                            *word = w;
                        }
                    }
                });
            let listed = some && user.contains(word.trim());
            let r = at(o, [11.0, 204.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Supprimer", "Remove"), listed, false).clicked()
                && user.remove_word(word.trim())
            {
                word.clear();
            }
            // LOC-03 §2.5.1: the words reach the .upr only on OK.
            let native = cfg!(not(target_arch = "wasm32"));
            let r = at(o, [131.0, 204.0, 75.0, 22.0]);
            let _import = wpf::button(ui, r, l("Importer...", "Import..."), native, false);
            let r = at(o, [211.0, 204.0, 75.0, 22.0]);
            let _export = wpf::button(ui, r, l("Exporter...", "Export..."), native, false);
            #[cfg(not(target_arch = "wasm32"))]
            {
                if _import.clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title(l("Importer", "Import"))
                        .pick_file()
                {
                    match std::fs::read(&p) {
                        Ok(b) => {
                            import_words(user, &b);
                            notice = Some(import_done());
                        }
                        Err(e) => error = Some(e.to_string()),
                    }
                }
                if _export.clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title(l("Exporter", "Export"))
                        .set_file_name(l("Sans titre.txt", "Untitled.txt"))
                        .save_file()
                {
                    match std::fs::write(&p, user.export()) {
                        Ok(()) => notice = Some(export_done()),
                        Err(e) => error = Some(e.to_string()),
                    }
                }
            }
            if wpf::button(ui, at(o, [131.0, 244.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [211.0, 244.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if shut {
            close = Some(false);
        }
        if close.is_some() {
            ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::NULL.with("spell_user_focus")));
        }
        if let Some(e) = error {
            self.error = Some(e);
        }
        if notice.is_some() {
            self.spell.notice = notice;
        }
        if let Some(text) = self.spell.notice {
            egui::Modal::new(egui::Id::NULL.with("spell_notice")).show(ctx, |ui| {
                ui.label(text);
                if ui.button("OK").clicked() {
                    self.spell.notice = None;
                }
            });
            return;
        }
        if close == Some(true)
            && let Some((_, new, old)) = &self.spell.user
            && new != old
        {
            // Only what the user changed: another application may have
            // added words to the file meanwhile.
            let saved = with(|d| {
                let u = d.user_mut()?;
                for w in old.words().iter().filter(|w| !new.contains(w)) {
                    u.remove_word(w);
                }
                for w in new.words().iter().filter(|w| !old.contains(w)) {
                    u.add_word(w).map_err(|e| e.to_string())?;
                }
                save_user(u)
            });
            // Not written: the dialog stays, with the words.
            if let Err(e) = saved {
                self.error = Some(e);
                return;
            }
        }
        if close.is_some() {
            self.spell.user = None;
        }
    }

    fn file_options_dialog(&mut self, ctx: &egui::Context) {
        let Some(underline) = self.spell.options.as_mut() else {
            return;
        };
        let mut close = None;
        let name = self.doc.as_ref().map_or("", |d| d.name.as_str());
        let title = format!(
            "{} “{name}”",
            l("Options de fichier pour", "File Options for")
        );
        let tab = &mut self.spell.options_tab;
        let login = &self.spell.auto_login;
        let login_on = &mut self.spell.login_on;
        let opts = &mut self.spell.file_opts;
        let (layouts, scripts) = &self.spell.pick;
        // VIS-38: a 479 × 448 px client area, six tabs.
        let shut = wpf::dialog(ctx, "file_options", &title, [479.0, 448.0], |ui| {
            use wpf::{INK, at};
            let o = wpf::origin(ui);
            let names = [
                l("Ouvrir", "Open"),
                l("Schéma", "Graphics"),
                l("Icône", "Icon"),
                l("Orthographe", "Spelling"),
                l("Texte", "Text"),
                l("Déclencheurs de script", "Script Triggers"),
            ];
            let page = at(o, [11.0, 61.0, 459.0, 371.0]);
            wpf::tab_captions(ui, o, 13.0, 41.0, &names, *tab);
            if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, *tab, page) {
                *tab = i;
            }
            match *tab {
                // Open: the file's "Log in using" as read; BaseCraft writes
                // none of this tab (greyed).
                0 => {
                    let caption = l(
                        "Version minimale autorisée à ouvrir ce fichier :",
                        "Minimum allowed version to open this file:",
                    );
                    wpf::text(ui, o, 24.0, 93.0, caption, INK);
                    let mut v = "12.0".to_string();
                    let name = l("Version minimale", "Minimum version");
                    wpf::text_box(ui, at(o, [279.0, 91.0, 90.0, 21.0]), &mut v, name, false);
                    let title = l("A l'ouverture", "File Opening");
                    wpf::group(ui, o, [24.0, 116.0, 435.0, 256.0], title, Color32::WHITE);
                    // SEC-01 v1.7: it can be unticked (the account and
                    // password greyed, their values shown); ticking it on
                    // again from off is not specified, so off stays greyed.
                    let on = login.is_some();
                    let caption = l("Connexion via :", "Log in using:");
                    wpf::check(ui, o, 35.0, 142.0, caption, login_on, login.is_some());
                    let guest = login.as_ref().is_some_and(|(a, _)| a == "[\u{e002}]");
                    let caption = l("Compte Invité", "Guest Account");
                    wpf::radio(ui, o, 142.0, 142.0, caption, guest, false);
                    let caption = l("Nom de compte et Mot de passe", "Account Name and Password");
                    wpf::radio(ui, o, 142.0, 163.0, caption, on && !guest, false);
                    let (acc, pw) = login.clone().unwrap_or_default();
                    let mut acc = if guest { String::new() } else { acc };
                    let mut dots = "•".repeat(if guest { 0 } else { pw.chars().count() });
                    let account = l("Compte", "Account");
                    wpf::text(
                        ui,
                        o,
                        57.0,
                        188.0,
                        &format!("{account}{}", l(" :", ":")),
                        INK,
                    );
                    wpf::text_box(
                        ui,
                        at(o, [145.0, 184.0, 275.0, 22.0]),
                        &mut acc,
                        account,
                        false,
                    );
                    let password = l("Mot de passe", "Password");
                    wpf::text(
                        ui,
                        o,
                        57.0,
                        215.0,
                        &format!("{password}{}", l(" :", ":")),
                        INK,
                    );
                    let r = at(o, [145.0, 211.0, 275.0, 22.0]);
                    wpf::text_box(ui, r, &mut dots, password, false);
                    for (x, y, fr, en, mut on) in [
                        (
                            35.0,
                            248.0,
                            "Autoriser l'authentification avec les informations stockées",
                            "Allow authentication using stored credentials",
                            true,
                        ),
                        (
                            57.0,
                            272.0,
                            "Passcode iOS ou iPadOS requis",
                            "Require iOS or iPadOS passcode",
                            false,
                        ),
                        (
                            40.0,
                            296.0,
                            "Afficher les rubriques de connexion même si OAuth ou AD FS est activé",
                            "Show sign-in fields even if OAuth or AD FS is enabled",
                            true,
                        ),
                    ] {
                        wpf::check(ui, o, x, y, l(fr, en), &mut on, false);
                    }
                    // APP-02 §2.2: bits `0040` and `4000`, and the layout
                    // reference (kept when the switch is off; the file opens
                    // on it either way, §2.6).
                    let on = opts.is_some();
                    let mut none = Default::default();
                    let f = opts.as_mut().map_or(&mut none, |o| &mut o.flags);
                    let caption = l("Activer le modèle :", "Switch to layout:");
                    wpf::check(ui, o, 40.0, 318.0, caption, &mut f.switch_layout, on);
                    let caption = l("Masquer toutes les barres d'outils", "Hide all toolbars");
                    wpf::check(ui, o, 40.0, 340.0, caption, &mut f.hide_toolbars, on);
                    let cur = opts.as_ref().and_then(|o| o.open_layout);
                    let shown = layouts
                        .iter()
                        .find(|(id, _)| Some(*id) == cur)
                        .map_or("", |(_, n)| n.as_str());
                    let items: Vec<(u32, &str, bool)> = layouts
                        .iter()
                        .map(|(id, n)| (*id, n.as_str(), Some(*id) == cur))
                        .collect();
                    // VIS-38: FileMaker's *Définir...* button, the layout
                    // chosen beside it.
                    wpf::text(ui, o, 248.0, 319.0, shown, INK);
                    // (A Mac's font needs a little more room.)
                    let wide = if cfg!(target_os = "macos") {
                        79.0
                    } else {
                        75.0
                    };
                    let r = at(o, [165.0, 316.0, wide, 22.0]);
                    let define = l("Définir...", "Specify...");
                    if let Some(v) = wpf::combo(ui, r, "fo_layout", define, on, &items)
                        && let Some(o) = opts.as_mut()
                    {
                        o.open_layout = Some(v);
                    }
                }
                1 => {
                    let on = opts.is_some();
                    let mut none = Default::default();
                    let f = opts.as_mut().map_or(&mut none, |o| &mut o.flags);
                    let caption = l(
                        "Ajouter des rubriques par défaut aux tables nouvellement définies",
                        "Add default fields to newly defined tables",
                    );
                    wpf::check(ui, o, 24.0, 76.0, caption, &mut f.default_fields, on);
                }
                3 => {
                    let title = l("Orthographe", "Spelling");
                    wpf::group(ui, o, [24.0, 74.0, 435.0, 94.0], title, Color32::WHITE);
                    let caption = l(
                        "Signaler les mots douteux par un soulignement spécial",
                        "Indicate questionable words with special underline",
                    );
                    wpf::check(ui, o, 35.0, 100.0, caption, underline, true);
                    // BaseCraft plays no sound: greyed, on *Non*.
                    wpf::radio(ui, o, 35.0, 124.0, l("Non", "Off"), true, false);
                    let caption = l(
                        "Bip sonore si orthographe douteuse",
                        "Beep on questionable spellings",
                    );
                    wpf::radio(ui, o, 35.0, 145.0, caption, false, false);
                }
                // Text (APP-02 §2.2): smart quotes, data entry, line
                // breaking, IME; stored only (their effect is not in the
                // spec), the data entry choice also read on opening (LOC-01).
                4 => {
                    use fmstore::file_options::TextEntry;
                    let on = opts.is_some();
                    let mut none = Default::default();
                    let f = opts.as_mut().map_or(&mut none, |o| &mut o.flags);
                    let caption = l("Guillemets typographiques", "Use smart quotes");
                    wpf::check(ui, o, 24.0, 76.0, caption, &mut f.smart_quotes, on);
                    let title = l("Saisie de données", "Data Entry");
                    wpf::group(ui, o, [24.0, 104.0, 435.0, 92.0], title, Color32::WHITE);
                    for (y, e, fr, en) in [
                        (
                            128.0,
                            TextEntry::System,
                            "Toujours utiliser les paramètres système en cours",
                            "Always use current system settings",
                        ),
                        (
                            150.0,
                            TextEntry::File,
                            "Toujours utiliser les paramètres enregistrés du fichier",
                            "Always use file's saved settings",
                        ),
                        (
                            172.0,
                            TextEntry::Ask,
                            "Demander si les paramètres diffèrent",
                            "Ask if settings differ",
                        ),
                    ] {
                        if wpf::radio(ui, o, 35.0, y, l(fr, en), f.text_entry == e, on) {
                            f.text_entry = e;
                        }
                    }
                    let title = l("Saut de ligne", "Line Breaking");
                    wpf::group(ui, o, [24.0, 208.0, 435.0, 70.0], title, Color32::WHITE);
                    let caption = l(
                        "Utiliser saut de ligne de type Asiatique",
                        "Use Asian language line breaking",
                    );
                    wpf::check(ui, o, 35.0, 232.0, caption, &mut f.asian_line_breaking, on);
                    let caption = l(
                        "Utiliser saut de ligne de type Latin",
                        "Use Roman language line breaking",
                    );
                    wpf::check(ui, o, 35.0, 254.0, caption, &mut f.roman_line_breaking, on);
                    let caption = l(
                        "Ecraser entrée en cas d'activation d'IME asiatique",
                        "Overwrite input on Asian IME activation",
                    );
                    wpf::check(ui, o, 24.0, 290.0, caption, &mut f.ime_overwrite, on);
                }
                // Script Triggers (§2.3): one script per event, no
                // parameter.
                5 => {
                    let none = l("<aucun>", "<none>");
                    for (i, (fr, en)) in [
                        ("SurOuverturePremiereFenetre", "OnFirstWindowOpen"),
                        ("SurFermetureDerniereFenetre", "OnLastWindowClose"),
                        ("SurOuvertureFenetre", "OnWindowOpen"),
                        ("SurFermetureFenetre", "OnWindowClose"),
                        ("SurModificationFichierAVPlayer", "OnFileAVPlayerChange"),
                        ("SurTransactionFenetre", "OnWindowTransaction"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let y = 80.0 + 32.0 * i as f32;
                        wpf::text(ui, o, 24.0, y + 4.0, l(fr, en), INK);
                        let cur = opts.as_mut().and_then(|o| *trigger_slot(o, i));
                        let items: Vec<(Option<u32>, &str, bool)> =
                            std::iter::once((None, none, cur.is_none()))
                                .chain(
                                    scripts
                                        .iter()
                                        .map(|(id, n)| (Some(*id), n.as_str(), cur == Some(*id))),
                                )
                                .collect();
                        let shown = items.iter().find(|x| x.2).map_or(none, |x| x.1);
                        let r = at(o, [230.0, y, 220.0, 22.0]);
                        let id = format!("fo_trigger{i}");
                        if let Some(v) = wpf::combo(ui, r, &id, shown, opts.is_some(), &items)
                            && let Some(o) = opts.as_mut()
                        {
                            *trigger_slot(o, i) = v;
                        }
                    }
                }
                _ => {
                    let s = l(
                        "BaseCraft n'enregistre pas encore ces options.",
                        "BaseCraft does not store these options yet.",
                    );
                    wpf::text(ui, o, 24.0, 76.0, s, wpf::INK_OFF);
                }
            }
            if wpf::button(ui, at(o, [315.0, 447.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [395.0, 447.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if shut {
            close = Some(false);
        }
        if close == Some(true) && self.spell.auto_login.is_some() && !self.spell.login_on {
            self.untick_log_in_using();
        }
        if close == Some(true)
            && let Some(on) = self.spell.options
            && let Some(d) = self.doc.as_mut()
        {
            let mut b = d.file.bytes().to_vec();
            let lay = fmstore::update::Layout::default();
            // APP-02: the whole of key `02 18` through
            // `fmstore::file_options`, and the data entry choice in key
            // `02 06` too (LOC-01); else only the underline bit.
            let entry = self.spell.file_opts.as_ref();
            let entry = entry.map(|o| o.flags.text_entry.option());
            let w = match self.spell.file_opts.take() {
                Some(mut o) => {
                    o.flags.underline_questionable = on;
                    let e = o.flags.text_entry;
                    fmstore::file_options::write_file_options(&mut b, &o, lay)
                        .and_then(|_| fmstore::file_options::set_data_entry_choice(&mut b, e, lay))
                        .map(|_| Some(()))
                }
                None => fmstore::file_options::write_underline_questionable(&mut b, on, lay)
                    .map(|w| w.map(drop)),
            };
            match w {
                Ok(Some(_)) => match d.file.replaced(b) {
                    Ok(f) => {
                        d.triggers = fmp12::triggers::triggers(&f).unwrap_or_default();
                        d.file = f;
                        // LOC-01 §2.3 item 2: a new choice counts at once.
                        if let Some(e) = entry.filter(|e| *e != d.db.data_entry) {
                            d.db.data_entry = e;
                            let mut now = calc::functions::use_system_formats();
                            now.option_changed(e);
                            calc::functions::set_use_system_formats(now.0);
                        }
                        self.dirty = true;
                        self.spell.underline = Some(on);
                    }
                    Err(e) => self.error = Some(e.to_string()),
                },
                Ok(None) => {}
                Err(e) => self.error = Some(format!("{e:?}")),
            }
        }
        if close.is_some() {
            self.spell.options = None;
        }
    }
}

impl App {
    /// *Connexion via* unticked (SEC-01 v1.7 §2.2): the file loses its
    /// stored account name, so its next opening shows the login dialog.
    fn untick_log_in_using(&mut self) {
        use fmp12::security::{self, Security};
        let Some(d) = self.doc.as_mut() else { return };
        let settled = d.db.settle_accounts(&mut d.file);
        let r = settled
            .and_then(|()| Security::load(&d.file))
            .map_err(|e| e.to_string())
            .and_then(|mut sec| {
                sec.auto_login = None;
                let session =
                    d.db.session()
                        .ok_or_else(|| crate::security_ui::denied().to_string())?;
                security::save(&d.file, session, &sec).map_err(|e| e.to_string())
            })
            .and_then(|b| d.file.replaced(b).map_err(|e| e.to_string()));
        match r {
            Ok(f) => {
                d.file = f;
                self.dirty = true;
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// The script reference of File Options' trigger `i`, in the order of
/// the *Déclencheurs de script* tab (APP-02 §2.3).
fn trigger_slot(o: &mut fmstore::file_options::FileOptions, i: usize) -> &mut Option<u32> {
    match i {
        0 => &mut o.on_first_window_open,
        1 => &mut o.on_last_window_close,
        2 => &mut o.on_window_open,
        3 => &mut o.on_window_close,
        4 => &mut o.on_file_av_player_change,
        _ => &mut o.on_window_transaction,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn export_done() -> &'static str {
    l("Exportation terminée.", "Export complete.")
}

#[cfg(not(target_arch = "wasm32"))]
fn import_done() -> &'static str {
    l("Importation terminée.", "Import complete.")
}

/// *Importer…*: the file's new words into `user`, skipping those the main
/// dictionary knows (LOC-03 §2.5.1).
#[cfg(not(target_arch = "wasm32"))]
fn import_words(user: &mut UserDictionary, file: &[u8]) {
    with(|d| {
        let none = WordList::default();
        let main = d.main.as_ref().and_then(|m| m.as_deref()).unwrap_or(&none);
        user.import(file, main);
    });
}

/// A red wavy underline from `x0` to `x1` around `y`.
fn wavy(p: &egui::Painter, x0: f32, x1: f32, y: f32) {
    let pts = (0..)
        .map(|i| x0 + 2.0 * i as f32)
        .take_while(|x| *x <= x1)
        .enumerate()
        .map(|(i, x)| egui::pos2(x, y + if i % 2 == 0 { 1.0 } else { -1.0 }))
        .collect();
    p.add(egui::Shape::line(pts, egui::Stroke::new(1.0, Color32::RED)));
}

/// The user dictionary's path shortened as FileMaker shows it: the drive,
/// « … » and the last three parts (a neutral one in the tests).
fn short_path(p: &str) -> String {
    if cfg!(test) && p.is_empty() {
        return "C:\\…\\Roaming\\BaseCraft\\User.upr".into();
    }
    let p = std::path::Path::new(p);
    let parts: Vec<String> = p.iter().map(|s| s.to_string_lossy().into_owned()).collect();
    let sep = std::path::MAIN_SEPARATOR_STR;
    match parts.len() {
        n if n > 5 => {
            let head = parts[0].trim_end_matches(sep);
            format!("{head}{sep}…{sep}{}", parts[n - 3..].join(sep))
        }
        _ => p.display().to_string(),
    }
}

fn bad_list() -> &'static str {
    l(
        "Ce fichier n'est pas une liste de mots lisible.",
        "This file is not a readable word list.",
    )
}

fn no_main() -> &'static str {
    if !prefs::get().dictionary.is_empty() {
        return l(
            "Le dictionnaire principal choisi est illisible : seul le dictionnaire utilisateur est utilisé.",
            "The main dictionary chosen cannot be read: only the user dictionary is used.",
        );
    }
    l(
        "Aucun dictionnaire principal n'est installé : seul le dictionnaire utilisateur est utilisé.",
        "No main dictionary is installed: only the user dictionary is used.",
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::ui_tests::harness_for;

    /// A file with one text field and one record holding `text`.
    fn notes_app(text: &str) -> App {
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let spec = fmp12::schema_edit::FieldSpec::new("Body", fmp12::schema::DataType::Text);
        let f = db.add_field(&mut file, t, &spec).unwrap();
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(f, text.into())]);
        let mut app = App::default();
        app.open("Notes".into(), db.save(&file).unwrap());
        app
    }

    /// Edit › Spelling › Check Record on a sample record with a tiny word
    /// list: Replace with a suggestion, Learn, Skip, Done; the record gets
    /// the replacement and a second check finds nothing.
    #[test]
    fn spelling_dialog_flow() {
        set_main(Some(WordList::parse("bonjour\nle\nmonde\n")));
        let mut h = harness_for(notes_app("Bonjour le mond zqx mond"));
        h.run_steps(2);
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert_eq!(c.word, "mond");
        assert_eq!(c.suggestions, ["monde"]);
        assert_eq!(
            (c.walk.words_checked(), c.walk.questionable_count()),
            (3, 1)
        );
        h.get_by_label("monde").click();
        h.run_steps(2);
        h.get_by_label(l("Remplacer", "Replace")).click();
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().word, "zqx");
        h.get_by_label(l("Enregistrer", "Learn")).click();
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().word, "mond");
        h.get_by_label(l("Ignorer tout", "Skip")).click();
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert!(c.walk.finished());
        assert_eq!(c.walk.status(), fmstore::spelling::STATUS_DONE);
        assert_eq!(c.walk.checked_text(), "5 mot(s) vérifié(s)");
        assert_eq!(c.walk.questionable_text(), "3 Douteux");
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(2);
        assert!(h.state().spell.check.is_none());
        let d = h.state().doc.as_ref().unwrap();
        let t = &d.db.tables[0];
        let f = t.fields.iter().find(|f| f.name == "Body").unwrap().id;
        assert_eq!(t.raw(0, f).unwrap(), "Bonjour le monde zqx mond");
        assert!(h.state().dirty);
        // Ignorer tout lasts for the session, Enregistrer is in the user
        // dictionary: nothing left.
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert!(c.walk.finished());
        assert_eq!(c.walk.questionable_count(), 0);
        assert!(with(|d| d.user.as_ref().unwrap().contains("zqx")));
    }

    /// SCR-D6 R20: a script waits while the window of its Check Record step
    /// is open. A record deleted since, or a value changed since, takes no
    /// correction: another record may be in its place.
    #[test]
    fn a_spelling_step_waits_and_writes_in_its_record() {
        use fmp12::scripts::id;
        set_main(Some(WordList::parse("bonjour\nle\nmonde\n")));
        let mut h = harness_for(notes_app("Bonjour le mond"));
        h.run_steps(2);
        let d = h.state_mut().doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let f = d.db.tables[0].field_by_name("Body").unwrap().id;
        for text in ["le le le le le le le", "Bonjour mond"] {
            let r = d.db.new_record(t).unwrap();
            d.db.set_values(t, r, &[(f, text.into())]);
        }
        let steps = [(19, "", ""), (id::SET_VARIABLE, "$$done", "1")];
        crate::ui_tests::add_script(&mut h, 900, "Spell", &steps);
        let a = h.state_mut();
        a.show_all();
        a.start_run(move |e, host| e.start(host, 900, None));
        h.run_steps(3);
        let done = |h: &egui_kittest::Harness<'_, App>| {
            let e = h.state().engine.as_ref().unwrap();
            e.session.globals.contains_key(&("$$done".to_string(), 1))
        };
        let body = |h: &egui_kittest::Harness<'_, App>, r: usize| {
            let d = h.state().doc.as_ref().unwrap();
            d.db.table(t).unwrap().raw(r, f).cloned().unwrap()
        };
        let fix = |h: &mut egui_kittest::Harness<'_, App>| {
            h.get_by_label("monde").click();
            h.run_steps(2);
            h.get_by_label(l("Remplacer", "Replace")).click();
            h.run_steps(2);
        };
        assert!(h.state().spell.check.is_some() && !done(&h), "it waits");
        fix(&mut h);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(3);
        assert!(done(&h) && h.state().active.is_none());
        assert_eq!(body(&h, 0), "Bonjour le monde");
        // The record goes while its words are being checked.
        let d = h.state_mut().doc.as_mut().unwrap();
        d.db.set_values(t, 0, &[(f, "Bonjour le mond".into())]);
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        fix(&mut h);
        h.state_mut().doc.as_mut().unwrap().db.delete_record(t, 0);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(2);
        assert_eq!(body(&h, 0), "le le le le le le le");
        // Its value changes.
        h.state_mut().open_spelling(Scope::FoundSet);
        h.run_steps(2);
        fix(&mut h);
        let d = h.state_mut().doc.as_mut().unwrap();
        d.db.set_values(t, 1, &[(f, "Un tout autre texte".into())]);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(2);
        assert_eq!(body(&h, 1), "Un tout autre texte");
    }

    /// 🔸 SCH-03 v1.4 §2.8: a correction in a field not modifiable is
    /// refused with its alert.
    #[test]
    fn spelling_leaves_a_field_not_modifiable() {
        set_main(Some(WordList::parse(
            "bonjour
le
monde
",
        )));
        let mut app = notes_app("Bonjour le mond");
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let mut auto = fmp12::schema_edit::FieldSpec::new("Auto", fmp12::schema::DataType::Text);
        auto.auto_enter.prohibit_modification = true;
        let auto = d.db.add_field(&mut d.file, t, &auto).unwrap();
        let body = d.db.tables[0].field_by_name("Body").unwrap().id;
        let v = [(body, String::new()), (auto, "Bonjour le mond".into())];
        d.db.set_values(t, 0, &v);
        let mut h = harness_for(app);
        h.run_steps(2);
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        h.get_by_label("monde").click();
        h.run_steps(2);
        h.get_by_label(l("Remplacer", "Replace")).click();
        h.run_steps(2);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(3);
        let app = h.state();
        assert_eq!(app.messages.len(), 1);
        assert_eq!(app.messages[0].1, crate::tr(crate::editing::NOT_MODIFIABLE));
        let t = &app.doc.as_ref().unwrap().db.tables[0];
        assert_eq!(t.raw(0, auto).unwrap(), "Bonjour le mond");
    }

    /// Edit › Spelling › Correct Word… (LOC-03 §2.1): the word at the
    /// insertion point of the field being edited opens the spelling
    /// dialog with its suggestions; none between words.
    #[test]
    fn correct_word() {
        use egui::text::{CCursor, CCursorRange};
        set_main(Some(WordList::parse(
            "bonjour
le
monde
",
        )));
        let mut app = notes_app("Bonjour le  mond");
        let t = app.doc.as_ref().unwrap().db.tables[0].clone();
        let f = t.fields.iter().find(|f| f.name == "Body").unwrap().id;
        app.menu_state.field = Some(crate::toolbar::Focus {
            id: egui::Id::NULL.with("body"),
            record: Some((t.id, 0, f)),
            find: None,
        });
        let at = |app: &mut App, c: usize| {
            app.menu_state.selection = Some(CCursorRange::one(CCursor::new(c)));
        };
        at(&mut app, 11);
        assert!(app.field_text(true).is_none());
        at(&mut app, 14);
        assert_eq!(app.field_text(true).map(|x| x.3), Some(12..16));
        app.open_spelling(Scope::Word);
        let c = app.spell.check.as_ref().unwrap();
        assert_eq!(c.word, "mond");
        assert_eq!(c.suggestions, ["monde"]);
        assert_eq!(c.walk.words_checked(), 1);
        set_main(None);
    }

    /// LOC-03 S13 through the User Dictionary dialog: Importer… merges
    /// the file's new words, « Importation terminée. », and the user
    /// dictionary gets them only on OK.
    #[test]
    fn user_dictionary_import() {
        set_main(Some(WordList::parse("maison\nepsilon\n")));
        let mut app = notes_app("x");
        app.open_user_dictionary();
        let mut h = harness_for(app);
        h.run_steps(2);
        let user = &mut h.state_mut().spell.user.as_mut().unwrap().1;
        import_words(user, b"maison\r\nzqxomega\r\nepsilon\r\nzqx_under\r\n");
        h.state_mut().spell.notice = Some(import_done());
        h.run_steps(2);
        assert!(h.query_by_label(import_done()).is_some());
        assert!(h.query_by_label("zqxomega").is_some());
        assert!(h.query_by_label("maison").is_none());
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(2);
        assert!(h.state().spell.notice.is_none() && h.state().spell.user.is_some());
        assert!(!with(|d| d.user.as_ref().unwrap().contains("zqxomega")));
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert!(h.state().spell.user.is_none());
        assert!(with(|d| {
            let u = d.user.as_ref().unwrap();
            u.contains("zqxomega") && u.contains("under") && !u.contains("epsilon")
        }));
    }

    /// File Options › Spelling writes the underline bit into the file, and
    /// the editor's layouter underlines what the dictionaries lack.
    #[test]
    fn underline_option() {
        let mut app = notes_app("x");
        let on = |a: &App| {
            fmstore::file_options::read_underline_questionable(a.doc.as_ref().unwrap().file.bytes())
                .unwrap()
        };
        let before = on(&app);
        app.open_file_options();
        app.spell.options = Some(!before.unwrap_or(false));
        let mut h = harness_for(app);
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert_eq!(on(h.state()), before.map(|b| !b));
        set_main(Some(WordList::parse("bonjour\n")));
        assert_eq!(questionable("Bonjour zqx"), vec![(8..11)]);
        set_main(None);
    }

    /// LOC-03 §2.3 « every text field »: the later repetitions too, and a
    /// correction goes back into its own.
    #[test]
    fn check_record_reads_every_repetition() {
        set_main(Some(WordList::parse("bonjour\n")));
        let mut app = notes_app("x");
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let mut spec = fmp12::schema_edit::FieldSpec::new("Rep", fmp12::schema::DataType::Text);
        spec.storage.repetitions = 3;
        let f = d.db.add_field(&mut d.file, t, &spec).unwrap();
        let body = d.db.tables[0].field_by_name("Body").unwrap().id;
        let second = engine::rep_key(f, 2);
        let v = [
            (body, String::new()),
            (f, "Bonjour".into()),
            (second, "Bonjjour".into()),
        ];
        d.db.set_values(t, 0, &v);
        app.open_spelling(Scope::Record);
        let c = app.spell.check.as_mut().unwrap();
        assert_eq!((c.word.as_str(), c.walk.words_checked()), ("Bonjjour", 2));
        c.word = "Bonjour".into();
        c.replace();
        let mut h = harness_for(app);
        h.run_steps(2);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(2);
        let t = &h.state().doc.as_ref().unwrap().db.tables[0];
        assert_eq!(t.raw(0, second).unwrap(), "Bonjour");
        set_main(None);
    }

    /// The record check of `app` with each word replaced by its first
    /// suggestion, then *Fin*.
    fn corrected(mut app: App) -> egui_kittest::Harness<'static, App> {
        app.open_spelling(Scope::Record);
        let c = app.spell.check.as_mut().unwrap();
        while !c.walk.finished() {
            c.word = c.suggestions[0].clone();
            c.replace();
        }
        let mut h = harness_for(app);
        h.run_steps(2);
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(3);
        assert!(h.state().spell.check.is_none());
        h
    }

    fn body(h: &egui_kittest::Harness<'_, App>) -> String {
        let t = &h.state().doc.as_ref().unwrap().db.tables[0];
        t.raw(0, t.field_by_name("Body").unwrap().id)
            .unwrap()
            .clone()
    }

    /// APP-11: each correction takes the style of the word it replaces, and
    /// what stands between two of them keeps its own.
    #[test]
    fn corrections_keep_the_styles() {
        use fmstore::styled::{CharStyle, mask};
        set_main(Some(WordList::parse(
            "bonjour
le
monde
",
        )));
        let mut app = notes_app("mond 😀 le mond");
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let f = d.db.tables[0].field_by_name("Body").unwrap().id;
        let plain = CharStyle::plain(12, [0, 0, 0, 255]);
        let mut large = CharStyle::plain(18, [0, 0, 0, 255]);
        large.set_mask(mask::SIZE);
        let mut st = engine::Styled::plain("mond 😀 le mond");
        // « le » and the last « mond » apart.
        st.chars = vec![(0, plain), (7, large), (9, plain), (10, large)];
        d.db.set_styled(t, 0, f, Some(st));
        let h = corrected(app);
        assert_eq!(body(&h), "monde 😀 le monde");
        let t = &h.state().doc.as_ref().unwrap().db.tables[0];
        let st = t.styled(0, f).unwrap();
        let large: String = (st.per_char(plain).iter().zip(st.text.chars()))
            .filter(|(s, _)| s.has(mask::SIZE))
            .map(|(_, c)| c)
            .collect();
        assert_eq!(large, "lemonde");
        set_main(None);
    }

    /// A correction is refused, with an alert, in a record the account may
    /// not edit and in one open in another window.
    #[test]
    fn corrections_need_the_record() {
        use fmp12::security::{self, Security};
        set_main(Some(WordList::parse(
            "bonjour
le
monde
",
        )));
        let mut app = notes_app("le mond");
        let t = app.doc.as_ref().unwrap().db.tables[0].id;
        assert!(app.park_new(99, t, 0));
        let h = corrected(app);
        assert_eq!(body(&h), "le mond");
        assert_eq!(h.state().messages.len(), 1);
        assert!(!h.state().dirty);

        let mut app = notes_app("le mond");
        let d = app.doc.as_mut().unwrap();
        let s = Security::load(&d.file).unwrap();
        let mut new = s.clone();
        // The read-only set.
        new.add_account(security::Account::new("viewer", "test123", s.sets[2].id));
        let b = security::save(&d.file, &s.login("Admin", "").unwrap(), &new).unwrap();
        d.file = d.file.replaced(b).unwrap();
        d.db = engine::Database::load_as(&d.file, "viewer", "test123").unwrap();
        let h = corrected(app);
        assert_eq!(body(&h), "le mond");
        assert_eq!(h.state().messages.len(), 1);
        assert!(!h.state().dirty);
        set_main(None);
    }

    /// VIS-66's list scrolls: the last of eight suggestions can be picked.
    #[test]
    fn every_suggestion_is_reachable() {
        set_main(Some(WordList::parse("ba\nca\nda\nfa\nga\nla\nma\nna\n")));
        let mut app = notes_app("za");
        app.open_spelling(Scope::Record);
        let mut h = harness_for(app);
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().suggestions.len(), 8);
        h.get_by_label("na").scroll_to_me();
        h.run_steps(8);
        h.get_by_label("na").click();
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().word, "na");
        set_main(None);
    }

    /// Select Dictionaries: a user dictionary created, then another chosen
    /// (LOC-03 §2.4, S09); a file that cannot be read is refused, and never
    /// written over by *Enregistrer*; the word list likewise.
    #[test]
    fn user_dictionary_files() {
        let dir = std::env::temp_dir().join(format!("bc_upr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n);
        let ok = |app: App| {
            let mut h = harness_for(app);
            h.run_steps(2);
            h.get_by_label("OK").click();
            h.run_steps(2);
            h.into_state()
        };
        let made = create_user(&file("made.upr")).unwrap();
        assert_eq!(std::fs::read(&made).unwrap(), fmstore::spelling::UPR_HEADER);
        let mut app = notes_app("x");
        app.open_dictionaries();
        app.spell.dicts.as_mut().unwrap().2 = made.clone();
        let mut app = ok(app);
        assert!(app.spell.dicts.is_none());
        learn_word("zqx").unwrap();
        let written = std::fs::read(&made).unwrap();
        assert!(written.ends_with(b"\r\n#zqx#0\r\n"));
        // A word another application added meanwhile is kept.
        let more = [&written[..], b"#zqxother#0\r\n"].concat();
        std::fs::write(&made, &more).unwrap();
        learn_word("zqxlast").unwrap();
        let now = UserDictionary::parse(&std::fs::read(&made).unwrap()).unwrap();
        assert_eq!(now.words(), ["zqx", "zqxlast", "zqxother"]);
        // So is one added while the dialog is open; what the user removes
        // goes. Nothing is written to a file that cannot be read by then.
        app.open_user_dictionary();
        let u = &mut app.spell.user.as_mut().unwrap().1;
        assert!(u.remove_word("zqxother") && u.add_word("zqxmine") == Ok(true));
        let more = [
            &std::fs::read(&made).unwrap()[..],
            b"#zqxthird#0
",
        ]
        .concat();
        std::fs::write(&made, b"").unwrap();
        let mut app = ok(app);
        assert!(app.error.take().is_some() && app.spell.user.is_some());
        assert_eq!(std::fs::read(&made).unwrap(), b"");
        std::fs::write(&made, &more).unwrap();
        let mut app = ok(app);
        assert!(app.spell.user.is_none());
        let now = UserDictionary::parse(&std::fs::read(&made).unwrap()).unwrap();
        assert_eq!(now.words(), ["zqx", "zqxlast", "zqxmine", "zqxthird"]);
        // Its disk away: not made anew, its words still count.
        let away = file("away.upr");
        std::fs::rename(&made, &away).unwrap();
        assert!(learn_word("autre").is_err() && !file("made.upr").exists());
        assert!(with(|d| d.user.as_ref().unwrap().contains("zqxmine")));
        std::fs::rename(&away, &made).unwrap();
        // Damaged: neither chosen, nor lost.
        let bad = file("bad.upr");
        let cut = &written[..written.len() - 4];
        std::fs::write(&bad, cut).unwrap();
        assert!(select_user(&bad).is_err());
        let mut p = prefs::get();
        p.extra
            .insert(USER_DICTIONARY.into(), bad.to_string_lossy().into_owned());
        prefs::set(p);
        DICTS.with(|d| d.borrow_mut().user = None);
        assert!(learn_word("autre").is_err());
        app.open_user_dictionary();
        assert!(app.spell.user.is_none() && app.error.take().is_some());
        assert_eq!(std::fs::read(&bad).unwrap(), cut);
        // Mended: read again at the next word.
        std::fs::write(&bad, &written).unwrap();
        learn_word("autre").unwrap();
        assert!(with(|d| d.user.as_ref().unwrap().contains("zqx")));
        // Not a word list: said, and the dialog stays.
        let list = file("words.dic");
        std::fs::write(&list, b"\0\0").unwrap();
        app.open_dictionaries();
        app.spell.dicts.as_mut().unwrap().0 = list.to_string_lossy().into_owned();
        let mut app = ok(app);
        assert!(app.spell.dicts.is_some() && app.error.take().is_some());
        std::fs::write(&list, b"1\n\xE9t\xE9/S\n").unwrap();
        ok(app);
        assert_eq!(questionable("été zqy"), vec![(6..9)]);
        std::fs::remove_dir_all(&dir).unwrap();
        prefs::set(prefs::Prefs::default());
        DICTS.with(|d| *d.borrow_mut() = Dicts::default());
    }

    /// Once a word list is chosen, the computer's own dictionary no longer
    /// counts, even when the list can't be read.
    #[test]
    fn a_chosen_word_list_counts_alone() {
        let own = || Some(Box::new(WordList::parse("water\n")) as Box<dyn Dictionary>);
        assert!(main_dictionary("", own).unwrap().contains("water"));
        let list = std::env::temp_dir().join(format!("basecraft-words-{}", std::process::id()));
        std::fs::write(&list, "fern\n").unwrap();
        let chosen = main_dictionary(list.to_str().unwrap(), own).unwrap();
        std::fs::remove_file(&list).unwrap();
        assert!(chosen.contains("fern") && !chosen.contains("water"));
        assert!(main_dictionary(list.to_str().unwrap(), own).is_none());
    }

    /// A word being typed that no dictionary knows is underlined. Without a
    /// main dictionary that would be every word, so none is.
    #[test]
    fn typed_words_are_underlined_with_a_main_dictionary() {
        for (main, want) in [(Some("bonjour\n"), vec!["zqx"]), (None, vec![])] {
            set_main(main.map(WordList::parse));
            // A new file has the option on.
            let mut h = harness_for(crate::ui_tests::shop_app());
            h.run_steps(3);
            crate::ui_tests::retype(&mut h, 1, "Bonjour zqx");
            h.run_steps(2);
            let mut found = Vec::new();
            for s in &h.output().shapes {
                let egui::Shape::Text(t) = &s.shape else {
                    continue;
                };
                let job = &t.galley.job;
                for x in &job.sections {
                    if !x.format.underline.is_empty() {
                        let word = x.byte_range.start.0..x.byte_range.end.0;
                        found.push(job.text[word].to_string());
                    }
                }
            }
            assert_eq!(found, want, "main dictionary: {main:?}");
        }
        set_main(None);
    }

    /// APP-02 vectors through File Options' OK: each change alone from the
    /// default (A01), read back from key `02 18` by `fmstore`; then a
    /// trigger chosen on the Script Triggers tab reaches the open file's
    /// triggers.
    #[test]
    fn file_options_dialog_vectors() {
        use fmstore::file_options::{FileOptions, Flags, TextEntry};
        let mut h = harness_for(notes_app("x"));
        h.run_steps(2);
        let mut ok = |change: &dyn Fn(&mut FileOptions)| -> u16 {
            let app = h.state_mut();
            app.open_file_options();
            let o = app.spell.file_opts.as_mut().unwrap();
            change(o);
            app.spell.options = Some(o.flags.underline_questionable);
            h.run_steps(2);
            h.get_by_label("OK").click();
            h.run_steps(2);
            let d = h.state().doc.as_ref().unwrap();
            fmstore::file_options::read_file_options(d.file.bytes())
                .unwrap()
                .unwrap()
                .flags
                .word()
        };
        assert_eq!(ok(&|_| {}), 0x8403, "A01");
        // A04–A12: one change at a time.
        type Change<'a> = (&'a str, u16, &'a dyn Fn(&mut Flags));
        let steps: [Change; 9] = [
            ("A04", 0x8443, &|f| f.switch_layout = true),
            ("A05", 0x0443, &|f| f.default_fields = false),
            ("A06", 0x0453, &|f| f.underline_questionable = false),
            ("A07", 0x045B, &|f| f.smart_quotes = true),
            ("A08", 0x045A, &|f| f.asian_line_breaking = false),
            ("A09", 0x0458, &|f| f.roman_line_breaking = false),
            ("A10", 0x045C, &|f| f.ime_overwrite = true),
            ("A11", 0x005C, &|f| f.text_entry = TextEntry::File),
            ("A12", 0x025C, &|f| f.text_entry = TextEntry::Ask),
        ];
        for (id, want, change) in steps {
            assert_eq!(ok(&|o| change(&mut o.flags)), want, "{id}");
        }
        let a13 = ok(&|o| {
            o.flags.switch_layout = false;
            o.on_window_open = Some(7);
        });
        assert_eq!(a13, 0x021C, "A13");
        // A script identifier of 128 or more (SCR-01 §2.3.1) comes back.
        ok(&|o| o.on_first_window_open = Some(163));
        ok(&|o| assert_eq!(o.on_first_window_open, Some(163)));
        let t = &h.state().doc.as_ref().unwrap().triggers;
        assert_eq!(
            t.file(fmp12::triggers::event::WINDOW_OPEN)
                .map(|t| t.script),
            Some(7)
        );
    }

    /// LOC-01 §2.3 item 2, ST-C: « Always use file's saved settings »
    /// chosen in File Options takes effect on the open file at once: Use
    /// System Formats is off, without closing the file.
    #[test]
    fn data_entry_choice_takes_effect_at_once() {
        use fmstore::file_options::TextEntry;
        let mut h = harness_for(notes_app("x"));
        h.run_steps(2);
        // Opened with « Always use current system settings ».
        let entry = |h: &egui_kittest::Harness<'_, App>| {
            format!("{:?}", h.state().doc.as_ref().unwrap().db.data_entry)
        };
        let state = || calc::functions::use_system_formats().0;
        assert_eq!((entry(&h).as_str(), state()), ("AlwaysSystem", true));
        let app = h.state_mut();
        app.open_file_options();
        app.spell.file_opts.as_mut().unwrap().flags.text_entry = TextEntry::File;
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        // Written in the file: reopened, it is read so.
        let d = h.state().doc.as_ref().unwrap();
        let read = fmstore::file_options::read_data_entry(d.file.bytes());
        let read = format!("{:?}", read.ok().flatten());
        let got = (read.as_str(), entry(&h), state());
        calc::functions::set_use_system_formats(false);
        assert_eq!(got, ("Some(File)", "AlwaysFile".to_string(), false));
    }

    /// SCR-12 / SCR-20: the Spelling and Open Menu Item steps open what
    /// their menu command opens; Check Selection checks the characters
    /// the script selected.
    #[test]
    fn steps_open_their_dialogs() {
        use script::{AppDialog as D, UiRequest};
        set_main(Some(WordList::parse(
            "bonjour
le
monde
",
        )));
        let mut app = notes_app("Bonjour le mond");
        let ctx = egui::Context::default();
        let t = app.doc.as_ref().unwrap().db.tables[0].clone();
        let f = t.fields.iter().find(|f| f.name == "Body").unwrap().id;
        let open = |app: &mut App, d| app.ui_request(&ctx, &UiRequest::Dialog(d));
        let sel = D::CheckSelection {
            table: t.id,
            record: 0,
            field: f,
            start: 11,
            len: 4,
        };
        assert_eq!(open(&mut app, sel), None, "the script waits");
        let c = app.spell.check.take().unwrap();
        assert_eq!((c.word.as_str(), c.walk.words_checked()), ("mond", 1));
        open(&mut app, D::CheckRecord);
        assert_eq!(app.spell.check.take().unwrap().word, "mond");
        open(&mut app, D::SpellingOptions);
        assert!(app.spell.options.is_some());
        assert_eq!(app.spell.options_tab, 3);
        open(&mut app, D::SelectDictionaries);
        assert!(app.spell.dicts.is_some());
        open(&mut app, D::UserDictionary);
        assert!(app.spell.user.is_some());
        open(&mut app, D::ManageThemes);
        assert!(app.manage_themes.is_some());
        open(&mut app, D::Favorites);
        assert_eq!(app.launch.tab, Some(crate::launch::Tab::Favorites));
        assert!(app.launch.open);
        open(&mut app, D::StarterSolution);
        assert_eq!(app.launch.tab, Some(crate::launch::Tab::Create));
        // SCR-25 §2.7 (D01): the script waits while Manage Database is
        // open, and goes on once it is closed.
        assert_eq!(open(&mut app, D::ManageDatabase), None);
        assert!(app.manage_db.is_some());
        assert_eq!(open(&mut app, D::ManageDatabase), None);
        app.manage_db = None;
        assert_eq!(
            open(&mut app, D::ManageDatabase),
            Some(script::Answer::Continue)
        );
        set_main(None);
    }
}
