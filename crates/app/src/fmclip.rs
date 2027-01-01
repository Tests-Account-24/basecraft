//! IO-08: Copy and Paste of FileMaker objects (custom functions, fields,
//! tables, value lists, scripts, steps, layout objects) in FileMaker's
//! clipboard formats, through `fmstore::clipboard`.
//!
//! The system clipboard ([`SysClip`]): on Windows, Copy writes the
//! registered `Mac-XM??` format (4-byte length + `fmxmlsnippet`, what
//! FileMaker reads) and the snippet's XML as text, and Paste reads those
//! formats first, so BaseCraft and FileMaker exchange objects. Elsewhere
//! (egui only has text) Copy puts the XML there as text. Copy also keeps
//! the format's data in an internal clipboard; Paste falls back to it,
//! or to a snippet pasted as text (Ctrl+V from a text editor).

use std::cell::RefCell;
use std::sync::Mutex;

use eframe::egui;
use fmstore::clipboard::{self as fc, CalcSite, Kind, Now, Pasted, Selection, Target};

use crate::clip_fields::PasteNames;

/// The last copy: its format's data (length + snippet).
static CLIP: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// What the numbers in Layout mode's last copy are called in its file.
static FROM: Mutex<Option<crate::clip_names::Names>> = Mutex::new(None);

/// The OS clipboard's FileMaker formats.
pub trait SysClip {
    /// Puts `data` in `kind`'s format and `text` as text on the clipboard,
    /// replacing it. False: not done (the caller puts the text there).
    fn set(&self, kind: Kind, data: &[u8], text: &str) -> bool;
    /// The data of the first `Mac-XM??` format on the clipboard, and
    /// whether the clipboard also has text.
    fn get(&self) -> Option<(Vec<u8>, bool)>;
    /// Whether the clipboard holds anything to paste (text or a
    /// FileMaker format); `None`: not known.
    fn has_content(&self) -> Option<bool> {
        None
    }
    /// Adds `rtf` as Rich Text Format, keeping what the clipboard holds.
    fn add_rtf(&self, _rtf: &str) -> bool {
        false
    }
}

fn rtf_id() -> egui::Id {
    egui::Id::NULL.with("app11_rtf")
}

/// APP-11 §2.5: a field's copied selection as RTF, added to the clipboard
/// next frame, once egui has put the text there (which empties it).
pub fn add_rtf_later(ctx: &egui::Context, rtf: String) {
    let n = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(rtf_id(), (n, rtf)));
}

/// [`add_rtf_later`]'s RTF, from the next frame on.
pub fn flush_rtf(ctx: &egui::Context) {
    let n = ctx.cumulative_pass_nr();
    let Some((at, rtf)) = ctx.data(|d| d.get_temp::<(u64, String)>(rtf_id())) else {
        return;
    };
    if n > at {
        ctx.data_mut(|d| d.remove::<(u64, String)>(rtf_id()));
        sys().add_rtf(&rtf);
    }
}

#[cfg(test)]
thread_local! {
    /// The tests' clipboard content flag (APP-10 C14), per test thread.
    pub static TEST_HAS_CONTENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// No OS formats: the web build, Linux, macOS, and the tests.
#[cfg(any(not(windows), test))]
pub struct NoOs;

#[cfg(any(not(windows), test))]
impl SysClip for NoOs {
    fn set(&self, _: Kind, _: &[u8], _: &str) -> bool {
        false
    }
    fn get(&self) -> Option<(Vec<u8>, bool)> {
        None
    }
    #[cfg(test)]
    fn has_content(&self) -> Option<bool> {
        Some(TEST_HAS_CONTENT.with(|c| c.get()))
    }
}

/// Windows' clipboard, the formats registered by name.
#[cfg(windows)]
pub struct Os;

#[cfg(windows)]
impl SysClip for Os {
    fn set(&self, kind: Kind, data: &[u8], text: &str) -> bool {
        use clipboard_win::{Clipboard, options::NoClear, raw};
        let Some(f) = raw::register_format(kind.format_name()) else {
            return false;
        };
        let Ok(_open) = Clipboard::new_attempts(10) else {
            return false;
        };
        raw::set(f.get(), data).is_ok() && raw::set_string_with(text, NoClear).is_ok()
    }
    fn get(&self) -> Option<(Vec<u8>, bool)> {
        use clipboard_win::{Clipboard, formats::CF_UNICODETEXT, raw};
        let _open = Clipboard::new_attempts(10).ok()?;
        let f = Kind::ALL
            .iter()
            .filter_map(|k| raw::register_format(k.format_name()))
            .find(|f| raw::is_format_avail(f.get()))?;
        let mut data = Vec::new();
        raw::get_vec(f.get(), &mut data).ok()?;
        Some((data, raw::is_format_avail(CF_UNICODETEXT)))
    }
    fn has_content(&self) -> Option<bool> {
        use clipboard_win::{Clipboard, formats::CF_UNICODETEXT, raw};
        let _open = Clipboard::new_attempts(10).ok()?;
        let fm = Kind::ALL
            .iter()
            .filter_map(|k| raw::register_format(k.format_name()))
            .any(|f| raw::is_format_avail(f.get()));
        Some(fm || raw::is_format_avail(CF_UNICODETEXT))
    }
    fn add_rtf(&self, rtf: &str) -> bool {
        use clipboard_win::{Clipboard, raw};
        let Some(f) = raw::register_format("Rich Text Format") else {
            return false;
        };
        let Ok(_open) = Clipboard::new_attempts(10) else {
            return false;
        };
        let mut data = rtf.as_bytes().to_vec();
        data.push(0);
        raw::set_without_clear(f.get(), &data).is_ok()
    }
}

/// The clipboard the app uses: Windows' outside the tests (which must
/// not depend on, or change, the desktop's clipboard).
fn sys() -> &'static dyn SysClip {
    #[cfg(all(windows, not(test)))]
    return &Os;
    #[cfg(any(not(windows), test))]
    &NoOs
}

/// APP-10 v1.1 §2.7: whether the clipboard holds something to paste;
/// `None` where it cannot be read.
pub fn has_content() -> Option<bool> {
    sys().has_content()
}

/// Copies `sel` of `file`, with the formulas as the application shows them
/// (function names in its language, IO-08 §2.2; numbers as in `loc`), to the internal clipboard, and its XML to the system
/// clipboard as text when `ctx` is given. `Ok(None)`: nothing to copy
/// (IO-08 §2.3).
pub fn copy(
    ctx: Option<&egui::Context>,
    file: &fmp12::File,
    sel: Selection<'_>,
    loc: calc::Locale,
) -> Result<Option<Kind>, String> {
    let names = fmp12::calc::FileNames::load(file).map_err(|e| e.to_string())?;
    let shown = |src: &str| crate::fr_names::display(&calc::parser::localize(src, loc));
    let text = |src: &[u8]| shown(&script::xmlcopy::calc_text(src, &names));
    let ed = match sel {
        Selection::Fields { .. } | Selection::Tables(_) => {
            Some(fmp12::schema_edit::Editor::open(file).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let extra = |t: u32, f: u32| match &ed {
        Some(ed) => crate::clip_fields::extra(ed, t, f, &shown),
        None => Default::default(),
    };
    let Some((kind, content)) = fc::copy_with(file.bytes(), sel, Some(&text), Some(&extra))
        .map_err(|e| format!("{e:?}"))?
    else {
        return Ok(None);
    };
    let data = fc::encode(kind, &content);
    let xml = fc::snippet(kind, &content);
    // egui's copy_text would replace the clipboard after the frame.
    if !sys().set(kind, &data, &xml)
        && let Some(ctx) = ctx
    {
        ctx.copy_text(xml);
    }
    if let Ok(mut c) = CLIP.lock() {
        *c = Some(data);
    }
    Ok(Some(kind))
}

/// The snippet to paste: the OS clipboard's `Mac-XM??` format when it
/// has one; else `text`, the system clipboard's text pasted with Ctrl+V,
/// when it is one (other text: nothing to paste); without text (Edit ›
/// Paste), the internal clipboard's.
pub fn snippet(text: Option<&str>) -> Option<String> {
    if let Some((data, _)) = sys().get()
        && let Ok((_, xml)) = fc::decode(&data)
    {
        return Some(xml);
    }
    match text {
        Some(t) => t.contains("<fmxmlsnippet").then(|| t.trim().to_string()),
        None => own(),
    }
}

/// The XML of BaseCraft's own last copy.
fn own() -> Option<String> {
    let data = CLIP.lock().ok()?.clone()?;
    fc::decode(&data).ok().map(|(_, xml)| xml)
}

/// Whether formula `src` parses in locale `loc` as FileMaker reads a
/// pasted one (LOC-01 v1.3): where the decimal mark is `,`, a number
/// written with `.` and a `,` between parameters do not. A comment alone
/// (what `fmstore` keeps of one that does not parse) does.
fn parses_in(src: &str, loc: calc::Locale, custom: calc::parser::Custom) -> bool {
    calc::parse_in(src, custom, loc).is_ok()
}

/// Pastes `xml` into the file `bytes` at `target`. Formulas are compiled
/// by the app's compiler (`fmp12::calc`) after being read with the active
/// locale (LOC-01 v1.3: `1,5` in fr-FR); one that does not parse there
/// is kept as a comment `/*…*/` by `fmstore`.
pub fn paste(
    bytes: &mut Vec<u8>,
    xml: &str,
    target: Target,
    db: &engine::Database,
) -> Result<Pasted, String> {
    let out = with_compiler(bytes, db, false, |bytes, compile, who, storage| {
        let out = fc::paste(bytes, xml, target, Some(compile), who, storage);
        out.map(|p| ((), p)).map_err(|e| match e {
            fc::ClipError::File(m) => m,
            e => format!("{e:?}"),
        })
    });
    out.map(|(_, p)| p)
}

/// Runs `make` on the file `bytes` with the app's compiler, then gives the
/// fields it made their options. `stored`: the formulas are written as the
/// file stores them (English names, `.`), not as this computer types them.
pub fn with_compiler<T>(
    bytes: &mut Vec<u8>,
    db: &engine::Database,
    stored: bool,
    make: impl FnOnce(
        &mut Vec<u8>,
        fc::Compiler<'_>,
        fmstore::tables::Author<'_>,
        fmstore::update::Layout,
    ) -> Result<(T, Pasted), String>,
) -> Result<(T, Pasted), String> {
    let loc = match stored {
        true => calc::value::en_us(),
        false => db.active_locale(),
    };
    let open = |bytes: &[u8]| -> Option<fmp12::File> {
        let mut file = fmp12::File::from_bytes(bytes.to_vec()).ok()?;
        file.set_external_tables(db.external_schema());
        Some(file)
    };
    // The names of the file as the paste leaves it, read again when it adds
    // something a formula can name.
    let cache: RefCell<Option<(u32, PasteNames)>> = RefCell::default();
    // IO-08 §2.2: the French application writes French function names.
    let read = |src: &str, names: &PasteNames| -> Option<String> {
        let src = &match stored {
            // Line breaks are LF in the XML.
            true => src.replace('\n', "\r"),
            false => crate::fr_names::english(src),
        };
        // Custom functions with their parameter counts.
        let all = fmp12::calc::Resolve::custom_functions(names);
        let custom = |n: &str| {
            let n = n.to_lowercase();
            (all.iter().find(|f| f.1.to_lowercase() == n)).map(|f| f.2)
        };
        parses_in(src, loc, &custom).then(|| calc::parser::delocalize(src, loc))
    };
    let compile = |src: &str, site: CalcSite<'_>, now: Now<'_>| -> Option<fmstore::scripts::Calc> {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|c| c.0 != now.version) {
            *cache = Some((
                now.version,
                PasteNames::load(&open(now.file)?, now.renamed).ok()?,
            ));
        }
        let names = &cache.as_ref()?.1;
        let c = match site {
            // A place for the formula `clip_fields::finish` writes, when
            // all the fields are there.
            CalcSite::Field { .. } => fmp12::calc::compile("\"\"", 0, names),
            CalcSite::CustomFunction { params } => {
                fmp12::calc::compile_function(&read(src, names)?, params, names)
            }
            CalcSite::Step => fmp12::calc::compile(&read(src, names)?, 0, names),
        };
        let c = c.ok()?;
        Some(fmstore::scripts::Calc {
            source: c.tokens,
            exec: c.compiled,
        })
    };
    let account = db
        .session()
        .map_or("Admin", |s| s.account_name())
        .to_string();
    let who = fmstore::tables::Author {
        user: &account,
        account: &account,
    };
    let storage = fmstore::update::Layout::default();
    let (made, mut out) = make(bytes, &compile, who, storage)?;
    if !out.fields.is_empty() {
        let file = open(bytes).ok_or("?")?;
        let names = PasteNames::load(&file, &out.renamed).map_err(|e| e.to_string())?;
        let mut ed = db.editor(&file).map_err(|e| e.to_string())?;
        crate::clip_fields::finish(&mut ed, &names, &mut out, &|src| read(src, &names));
        *bytes = ed.finish().map_err(|e| e.to_string())?;
    }
    Ok((made, out))
}

/// The message for what a paste left out.
pub fn left_out(skipped: &[String]) -> Option<String> {
    let what = crate::i18n::tr("Pasted with changes:");
    (!skipped.is_empty()).then(|| format!("{what}\n{}", skipped.join("\n")))
}

/// Pastes the clipboard (`text`: what Ctrl+V brought) into the open
/// file's schema (fields of `table`, or tables, custom functions, value
/// lists) and reloads it. `Ok(None)`: nothing to paste.
pub fn paste_schema(
    d: &mut crate::Doc,
    text: Option<&str>,
    target: Target,
) -> Result<Option<Pasted>, String> {
    let Some(xml) = snippet(text) else {
        return Ok(None);
    };
    crate::design::write_layouts(d)?;
    let mut bytes = d.file.bytes().to_vec();
    let out = paste(&mut bytes, &xml, target, &d.db)?;
    d.db.reload_schema(&mut d.file, bytes)
        .map_err(|e| e.to_string())?;
    Ok(Some(out))
}

/// The file with the layout being edited written in.
fn layout_bytes(ds: &crate::design::Designer, d: &crate::Doc) -> Result<Vec<u8>, String> {
    let mut layouts = d.db.layouts.clone();
    match layouts.iter_mut().find(|l| l.id == ds.layout.id) {
        Some(l) => *l = ds.layout.clone(),
        None => layouts.push(ds.layout.clone()),
    }
    fmp12::save::save_layouts_with_icons(&d.file, &layouts, &ds.all_pictures(d))
        .map_err(|e| e.to_string())
}

/// Layout mode's Copy: the selected objects as `Mac-XML2` too (the
/// internal object list stays what BaseCraft pastes, every kind of
/// object included). An error: that list is the only copy.
pub fn copy_layout(
    ds: &crate::design::Designer,
    d: &crate::Doc,
    ctx: Option<&egui::Context>,
) -> Result<(), String> {
    let Some(ids) = ds.clip_ids().filter(|i| !i.is_empty()) else {
        return Ok(());
    };
    if let Ok(mut f) = FROM.lock() {
        *f = crate::clip_names::Names::of(d, ds, &ds.copies());
    }
    let file = d.file.replaced(layout_bytes(ds, d)?);
    let sel = Selection::LayoutObjects {
        layout: ds.layout.id,
        ids: &ids,
    };
    copy(
        ctx,
        &file.map_err(|e| e.to_string())?,
        sel,
        d.db.active_locale(),
    )?;
    Ok(())
}

/// Pastes a `Mac-XML2` snippet onto the layout being edited: the objects
/// `fmstore` creates join it as new objects, selected. The number pasted.
#[cfg(test)]
pub fn paste_layout(ds: &mut crate::design::Designer, d: &crate::Doc, xml: &str) -> usize {
    paste_xml(ds, d, xml).0.len()
}

/// Pastes `xml` as `paste_layout`: the objects, as made in a copy of the
/// file, the fonts that copy got for them, and what was left out.
fn paste_xml(
    ds: &mut crate::design::Designer,
    d: &crate::Doc,
    xml: &str,
) -> (Vec<u64>, Vec<fmstore::themes::Font>, Vec<String>) {
    let none = |e: &str| (vec![], vec![], vec![e.to_string()]);
    let mut bytes = match layout_bytes(ds, d) {
        Ok(b) => b,
        Err(e) => return none(&e),
    };
    let id = ds.layout.id;
    let skipped = match paste(&mut bytes, xml, Target::Layout(id), &d.db) {
        Ok(p) => p.skipped,
        Err(e) => return none(&e),
    };
    let fonts = |b: &[u8]| fmstore::themes::read_fonts(b).unwrap_or_default();
    let had = fonts(d.file.bytes());
    let mut fonts = fonts(&bytes);
    fonts.retain(|id, _| !had.contains_key(id));
    let icons = fmstore::icons::read_icons(&bytes).unwrap_or_default();
    let Some(l) = fmp12::File::from_bytes(bytes)
        .and_then(|f| fmp12::layouts::layouts(&f))
        .ok()
        .and_then(|all| all.into_iter().find(|l| l.id == id))
    else {
        return none("?");
    };
    let mut new: Vec<_> = l
        .objects
        .into_iter()
        .filter(|o| !ds.layout.objects.iter().any(|x| x.id == o.id))
        .collect();
    let theme = fmp12::theme::of_layout(&d.db.themes, &ds.layout);
    for o in &mut new {
        o.style_raw =
            crate::design::without_idle_none(theme.as_deref(), &o.style_raw, fmp12::theme::NORMAL);
        // An icon the paste added to the copy's library, in this file's.
        if let Some(i) = &mut o.icon
            && let Some(icon) = icons.get(&i.picture)
        {
            i.picture = ds.icon_picture(d, &icon.name, icon.svg.as_bytes());
        }
    }
    let ids = new.iter().map(|o| o.id).collect();
    ds.paste_objects(new, 0.0);
    (ids, fonts.into_values().collect(), skipped)
}

/// Layout mode's Paste of what another file copied (`text` as for
/// [`snippet`]): a snippet that is not BaseCraft's own last copy
/// (FileMaker's, say) through `fmstore`, BaseCraft's own object list by
/// names ([`crate::clip_names`]). What the file does not have goes to
/// `error`. False: neither (the canvas pastes its own object list).
pub fn paste_foreign(
    ds: &mut crate::design::Designer,
    d: &mut crate::Doc,
    text: Option<&str>,
    error: &mut Option<String>,
) -> bool {
    let missing = match snippet(text) {
        Some(xml) if Some(&xml) != own().as_ref() => {
            let (_, fonts, missing) = paste_xml(ds, d, &xml);
            // In the order of their numbers: they get the same ones here.
            for f in fonts {
                ds.ensure_font(d, &f.name, f.face.as_deref());
            }
            missing
        }
        None if text.is_some() => return false,
        _ => {
            let from = FROM.lock();
            let Ok(Some(from)) = from.as_deref() else {
                return false;
            };
            if from.same_file(d) {
                return false;
            }
            let objs = crate::design::Designer::clipboard();
            match crate::clip_names::carry(objs, from, ds, d) {
                Some((objs, missing)) => {
                    ds.paste_objects(objs, 0.0);
                    missing
                }
                None => vec!["?".into()],
            }
        }
    };
    if let Some(m) = left_out(&missing) {
        *error = Some(m);
    }
    true
}

/// Layout mode's Copy and Paste keys, before the canvas's own: Copy also
/// writes `Mac-XML2`; a snippet pasted as text that is not BaseCraft's
/// own copy goes through `fmstore` (texts, fields, rectangles and lines),
/// and the paste is then consumed so the internal clipboard is not
/// pasted too.
pub fn layout_keys(
    ds: &mut crate::design::Designer,
    d: &mut crate::Doc,
    ctx: &egui::Context,
    error: &mut Option<String>,
) {
    if ds.clip_ids().is_none() {
        return;
    }
    let (copied, pasted) = keys(ctx);
    if copied && let Err(e) = copy_layout(ds, d, Some(ctx)) {
        *error = Some(e);
    }
    let Some(text) = pasted else { return };
    // BaseCraft's own copy: the canvas pastes its object list.
    if !paste_foreign(ds, d, text.as_deref(), error) {
        if snippet(text.as_deref()).is_some() {
            return;
        }
        // LAY-09 v1.8 §2.5 (P11): plain text, nothing selected: a new text
        // object (with a selection, the paste is consumed as before).
        if let Some(t) = text.as_deref()
            && !ds.has_selection()
        {
            ds.paste_plain_text(t);
        }
    }
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Paste(_) => false,
            egui::Event::Key { key, modifiers, .. } => !(*key == egui::Key::V && modifiers.command),
            _ => true,
        })
    });
}

/// The Copy, Cut and Paste of this frame when no text field has the
/// focus: (copy, paste with the system clipboard's text). egui sends no
/// Paste when the clipboard has no text, as after FileMaker's Copy: then
/// Ctrl+V's release is the paste (`Some(None)`), when the OS clipboard
/// has a `Mac-XM??` format and no text.
pub fn keys(ctx: &egui::Context) -> (bool, Option<Option<String>>) {
    if ctx.memory(|m| m.focused()).is_some() {
        return (false, None);
    }
    ctx.input(|i| {
        let mut out = (false, None);
        // (Ctrl+Alt+C and Ctrl+Alt+V are the styles'.)
        for e in i.events.iter().filter(|_| !i.modifiers.alt) {
            match e {
                egui::Event::Copy | egui::Event::Cut => out.0 = true,
                egui::Event::Paste(t) => out.1 = Some(Some(t.clone())),
                // ponytail: needs V released before Ctrl; catching the
                // press needs a key hook (`unsafe` or another crate).
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed: false,
                    modifiers,
                    ..
                } if modifiers.command
                    && out.1.is_none()
                    && sys().get().is_some_and(|(_, text)| !text) =>
                {
                    out.1 = Some(None)
                }
                _ => {}
            }
        }
        out
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use fmstore::clipboard::Selection;

    /// The clipboard is one for the process: one test at a time.
    pub(crate) static ONE: Mutex<()> = Mutex::new(());

    /// IO-08 P1/P3: a field copied and pasted into its own table, and a
    /// script copied and pasted into the same file, get « 2 » names;
    /// formulas go through the app's compiler in the active locale.
    #[test]
    fn copy_paste_field_and_script() {
        let _one = ONE.lock();
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        let (tid, size) = (t.id, t.field_by_name("Size").unwrap().id);
        let kind = copy(
            None,
            &d.file,
            Selection::Fields {
                table: tid,
                ids: &[size],
            },
            d.db.active_locale(),
        )
        .unwrap();
        assert_eq!(kind, Some(Kind::Fields));
        // A layout changed and not written yet stays so.
        d.db.layouts[0].parts[0].height += 20.0;
        let height = d.db.layouts[0].parts[0].height;
        let p = paste_schema(d, None, Target::Table(tid)).unwrap().unwrap();
        assert_eq!(p.created.len(), 1, "{p:?}");
        assert_eq!(d.db.layouts[0].parts[0].height, height);
        let t = d.db.tables.iter().find(|t| t.id == tid).unwrap();
        assert!(t.field_by_name("Size 2").is_some());
        // Pasting a snippet typed as text: the text wins.
        let xml = "<fmxmlsnippet type=\"FMObjectList\"><CustomFunction id=\"99\" functionArity=\"1\" \
            visible=\"True\" parameters=\"x\" name=\"cf2\"><Calculation><![CDATA[x * 2]]></Calculation>\
            </CustomFunction></fmxmlsnippet>";
        paste_schema(d, Some(xml), Target::File).unwrap().unwrap();
        assert!(d.db.custom_functions.list.iter().any(|f| f.name == "cf2"));
        assert!(
            paste_schema(d, Some("plain text"), Target::File)
                .unwrap()
                .is_none()
        );

        // A script with a Set Variable step, copied then pasted.
        let s = script::text::Names {
            db: &d.db,
            scripts: &[],
        }
        .compile("1 + 2")
        .unwrap();
        let mut sc = fmp12::scripts::Script {
            id: 1,
            name: "S1".into(),
            ..Default::default()
        };
        let mut step = fmp12::scripts::Step::new(fmp12::scripts::id::SET_VARIABLE);
        step.params = fmp12::scripts::StepParams::SetVariable {
            name: "$x".into(),
            value: Some(s),
            repetition: None,
        };
        sc.steps.push(step);
        let mut bytes = fmp12::scripts_save::save_scripts(&d.file, &[sc]).unwrap();
        let file = d.file.replaced(bytes.clone()).unwrap();
        copy(None, &file, Selection::Scripts(&[1]), d.db.active_locale())
            .unwrap()
            .unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains("name=\"S1\""), "{xml}");
        let p = paste(&mut bytes, &xml, Target::File, &d.db).unwrap();
        assert!(p.skipped.is_empty(), "{p:?}");
        let file = fmp12::File::from_bytes(bytes).unwrap();
        let scripts = fmp12::scripts::scripts(&file).unwrap();
        let names: Vec<&str> = scripts.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["S1", "S1 2"]);
        assert_eq!(scripts[1].steps.len(), 1);

        // LOC-01 v1.3: a pasted formula is read with the active locale;
        // one that does not parse there is kept as a comment.
        let bad = match d.db.active_locale().decimal_sep {
            ',' => "1.5 + 0",
            _ => "1,5 + 0",
        };
        let xml = xml.replace("1 + 2", bad);
        let mut bytes = file.bytes().to_vec();
        paste(&mut bytes, &xml, Target::File, &d.db).unwrap();
        let file = fmp12::File::from_bytes(bytes).unwrap();
        let scripts = fmp12::scripts::scripts(&file).unwrap();
        let n = script::text::Names {
            db: &d.db,
            scripts: &scripts,
        };
        let fmp12::scripts::StepParams::SetVariable { value, .. } = &scripts[2].steps[0].params
        else {
            panic!("not Set Variable");
        };
        assert_eq!(n.calc(value.as_ref().unwrap()), format!("/*{bad}*/"));
    }

    /// A French interface on a computer whose decimal mark is a comma.
    struct French;
    impl French {
        fn on(d: &mut crate::Doc) -> Self {
            calc::functions::set_use_system_formats(false);
            crate::i18n::set_french(Some(true));
            d.db.locale.decimal = ',';
            d.db.locale.list_separator = ';';
            French
        }
    }
    impl Drop for French {
        fn drop(&mut self) {
            crate::i18n::set_french(None);
        }
    }

    /// Every field of « Invoices » and its options, copied and pasted into
    /// the same table, then with the table: the pasted formulas name the
    /// pasted fields, and the texts are the French application's.
    #[test]
    fn fields_keep_their_options() {
        use fmp12::schema::{AutoStamp, DataType, NoMatch, SummaryOp};
        use fmp12::schema_edit::{FieldSpec, FieldType};
        let _one = ONE.lock();
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let t =
            d.db.tables
                .iter()
                .find(|t| t.name == "Invoices")
                .unwrap()
                .id;
        let mut specs = vec![];
        let ed = d.db.editor(&d.file).unwrap();
        let client = ed.field_id(t, "ClientId").unwrap();
        // Uses a calculation made after it: a place of its own in the order.
        let mut total = FieldSpec::calculated("Total", DataType::Number, "ClientId * 1.2");
        if let FieldType::Calculated {
            stored, skip_empty, ..
        } = &mut total.field_type
        {
            (*stored, *skip_empty) = (false, false);
        }
        specs.push(total);
        let twice = "Round ( ClientId * 2.5 ; 1 )";
        let mut twice = FieldSpec::calculated("Twice", DataType::Number, twice);
        if let FieldType::Calculated { skip_empty, .. } = &mut twice.field_type {
            *skip_empty = true;
        }
        specs.push(twice);
        let mut sum = FieldSpec::summary("Sum", SummaryOp::Total, client);
        if let FieldType::Summary { running, by, .. } = &mut sum.field_type {
            (*running, *by) = (true, Some(client));
        }
        sum.repetitions_individually = true;
        specs.push(sum);
        let mut serial = FieldSpec::new("No", DataType::Number);
        serial.auto_enter.serial = Some("7".into());
        serial.auto_enter.serial_increment = 3;
        serial.auto_enter.serial_on_commit = true;
        serial.validation.range = Some(("1".into(), "900".into()));
        serial.validation.calculation = Some("ClientId > 1.5".into());
        serial.storage.auto_index = false;
        serial.index_language = Some(2);
        specs.push(serial);
        let mut made = FieldSpec::new("Made", DataType::Timestamp);
        made.auto_enter.stamp = Some(AutoStamp::CreationTimestamp);
        specs.push(made);
        let mut auto = FieldSpec::new("Auto", DataType::Text);
        auto.auto_enter.calculation = Some("Upper ( ClientId & 1.5 )".into());
        (
            auto.auto_enter.replace_existing,
            auto.auto_enter.always_evaluate,
        ) = (true, true);
        specs.push(auto);
        for s in &specs {
            d.db.add_field(&mut d.file, t, s).unwrap();
        }
        let name = {
            let ed = d.db.editor(&d.file).unwrap();
            let f = ed.field_id(t, "ClientName").unwrap();
            let mut s = ed.field_spec(t, f).unwrap();
            s.auto_enter.lookup.as_mut().unwrap().no_match = NoMatch::Constant("?".into());
            (f, s)
        };
        d.db.edit_schema(&mut d.file, |ed| ed.set_field(t, name.0, &name.1))
            .unwrap();
        let _french = French::on(d);
        let loc = d.db.active_locale();
        assert_eq!(loc.decimal_sep, ',');
        let all: Vec<u32> = (d
            .db
            .tables
            .iter()
            .find(|x| x.id == t)
            .unwrap()
            .fields
            .iter())
        .map(|f| f.id)
        .collect();
        let sel = Selection::Fields {
            table: t,
            ids: &all,
        };
        copy(None, &d.file, sel, loc).unwrap();
        let xml = snippet(None).unwrap();
        for part in [
            "Arrondi ( ClientId * 2,5 ; 1 )",
            "Majuscule ( ClientId & 1,5 )",
            "<Serial increment=\"3\" nextValue=\"7\" generate=\"OnCommit\">",
            "lookup=\"True\"",
            "alwaysEvaluate=\"True\"",
        ] {
            assert!(xml.contains(part), "{part}: {xml}");
        }
        let p = paste_schema(d, None, Target::Table(t)).unwrap().unwrap();
        assert_eq!(p.skipped, Vec::<String>::new());
        assert_eq!(p.created.len(), all.len());
        let ed = d.db.editor(&d.file).unwrap();
        // `s` with the pasted fields' names.
        let id = |n: &str| ed.field_id(t, n).unwrap();
        let second = |mut s: FieldSpec| {
            s.name += " 2";
            let calc = |c: &mut String| *c = c.replace("ClientId", "ClientId 2");
            match &mut s.field_type {
                FieldType::Calculated { formula, .. } => calc(formula),
                FieldType::Summary { field, by, .. } => {
                    *field = id("ClientId 2");
                    *by = by.map(|_| id("ClientId 2"));
                }
                FieldType::Normal => {}
            }
            s.auto_enter.calculation.iter_mut().for_each(calc);
            s.validation.calculation.iter_mut().for_each(calc);
            s
        };
        for f in &all {
            let was = ed.field_spec(t, *f).unwrap();
            let now = ed.field_spec(t, id(&format!("{} 2", was.name))).unwrap();
            assert_eq!(now, second(was));
        }
        // SCH-03 §2.3 (O35–O37): what the lists of a calculation say.
        let lists = |n: &str| {
            let fc = fmstore::fields::read_fields(d.file.bytes(), t).unwrap();
            fc.named(n).unwrap().lists.clone()
        };
        let keys = |n: &str| lists(n).into_values().collect::<Vec<_>>();
        for n in ["Total", "Twice"] {
            assert_eq!(keys(&format!("{n} 2")), keys(n), "{n}");
        }

        // The whole table: its occurrence is not related to Clients.
        copy(None, &d.file, Selection::Tables(&[t]), loc).unwrap();
        let p = paste_schema(d, None, Target::File).unwrap().unwrap();
        assert!(
            p.skipped.len() == 2 && p.skipped.iter().all(|s| s.contains("lookup")),
            "{:?}",
            p.skipped
        );
        let ed = d.db.editor(&d.file).unwrap();
        let t2 = ed.table_id("Invoices 2").unwrap();
        for f in &all {
            let was = ed.field_spec(t, *f).unwrap();
            let id = ed.field_id(t2, &was.name).unwrap();
            let now = ed.field_spec(t2, id).unwrap();
            match (&was.field_type, &now.field_type) {
                (FieldType::Summary { op, .. }, FieldType::Summary { op: b, field, .. }) => {
                    assert_eq!((op, Some(*field)), (b, ed.field_id(t2, "ClientId")));
                }
                (a, b) => assert_eq!(a, b),
            }
            assert_eq!(now.auto_enter.calculation, was.auto_enter.calculation);
            assert_eq!(now.validation, was.validation);
        }
    }

    /// A formula that does not parse is kept whole as a comment, and said.
    #[test]
    fn a_wrong_formula_is_kept_and_said() {
        let _one = ONE.lock();
        let mut app = crate::ui_tests::shop_app();
        let d = app.doc.as_mut().unwrap();
        let t =
            d.db.tables
                .iter()
                .find(|t| t.name == "Invoices")
                .unwrap()
                .id;
        let bad = "1 + /* note ( \"a*/b\" /*";
        let xml = format!(
            "<fmxmlsnippet type=\"FMObjectList\"><Field id=\"1\" dataType=\"Number\" fieldType=\"Calculated\" name=\"Bad\"><Calculation table=\"x\"><![CDATA[{bad}]]></Calculation></Field></fmxmlsnippet>"
        );
        let p = paste_schema(d, Some(&xml), Target::Table(t))
            .unwrap()
            .unwrap();
        assert_eq!(p.skipped, ["field Bad: formula kept as a comment"]);
        let ed = d.db.editor(&d.file).unwrap();
        let spec = ed.field_spec(t, ed.field_id(t, "Bad").unwrap()).unwrap();
        let fmp12::schema_edit::FieldType::Calculated { formula, .. } = spec.field_type else {
            panic!("not a calculation");
        };
        assert_eq!(formula, format!("/*{bad}*/"));
        // Two functions that call each other, in either order.
        let cf = |n: &str, f: &str| {
            format!(
                "<CustomFunction id=\"9\" functionArity=\"1\" visible=\"True\" parameters=\"x\" name=\"{n}\"><Calculation><![CDATA[{f}]]></Calculation></CustomFunction>"
            )
        };
        let xml = format!(
            "<fmxmlsnippet type=\"FMObjectList\">{}{}</fmxmlsnippet>",
            cf("one", "two ( x )"),
            cf("two", "one ( x )")
        );
        for n in ["one", "one 2"] {
            let p = paste_schema(d, Some(&xml), Target::File).unwrap().unwrap();
            assert!(p.skipped.is_empty(), "{p:?}");
            let all = &d.db.custom_functions;
            let f = all.list.iter().find(|f| f.name == n).unwrap();
            assert_eq!(
                all.formulas[&f.id],
                format!("{} ( x )", n.replace("one", "two"))
            );
        }
    }

    /// Layout mode: Copy writes the selected objects as `Mac-XML2`; that
    /// snippet pasted through `fmstore` adds the fields again.
    #[test]
    fn layout_objects() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        ds.select_all();
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(
            xml.starts_with("<?xml") && xml.contains("LayoutObjectList"),
            "{xml}"
        );
        let fields =
            |ds: &crate::design::Designer| ds.layout.objects.iter().filter(|o| o.kind == 1).count();
        let before = fields(&ds);
        assert!(before >= 3);
        assert!(paste_layout(&mut ds, d, &xml) >= 3);
        assert_eq!(fields(&ds), 2 * before);
    }

    /// LAY-10 §2.4: an icon not saved yet is copied with its (bar) button, and
    /// pasted from the XML into a file without it.
    #[test]
    fn a_new_icon_goes_with_its_button() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        ds.insert_now(crate::design::Tool::ButtonBar);
        let svg = "<svg viewBox=\"0 0 9 9\"><g class=\"fm_fill\"><rect/></g></svg>";
        let picture = ds.icon_picture(d, "ic.svg", svg.as_bytes());
        let icon = fmp12::layouts::Icon {
            picture,
            size: 24,
            position: fmp12::layouts::icon_position::TOP,
        };
        let button = |ds: &crate::design::Designer| {
            let all = ds.layout.objects.iter().filter(|o| o.kind == 10);
            all.max_by_key(|o| o.id).unwrap().id
        };
        let id = button(&ds);
        let objects = ds.layout.objects.iter_mut();
        (objects.filter(|o| o.id == id)).for_each(|o| o.icon = Some(icon));
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains("<Type>GLPH</Type>"), "{xml}");
        let mut other = crate::design::Designer::new(d, app.layout);
        assert!(other.all_pictures(d).len() < ds.all_pictures(d).len());
        assert!(paste_layout(&mut other, d, &xml) > 0);
        let id = button(&other);
        let got = other.layout.objects.iter().find(|o| o.id == id).unwrap();
        let got = got.icon.unwrap();
        assert_eq!((got.size, got.position), (icon.size, icon.position));
        let stored = &other.all_pictures(d)[&got.picture];
        assert_eq!(stored.streams[b"SVG "], svg.as_bytes());
    }

    /// APP-09 v1.3 §2.7: a popover button copied as layout XML holds its
    /// popover, the side in `<PopoverObj position>`; pasted from it, both
    /// are made again, linked, on that side; an unknown side is 0.
    #[test]
    fn popover_side_in_the_xml() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        ds.insert_now(crate::design::Tool::PopoverButton);
        // The newest button's popover (new objects come first).
        let popover = |ds: &crate::design::Designer| {
            let os = &ds.layout.objects;
            let b = os.iter().find(|o| o.kind == 14).unwrap();
            let pop = os.iter().find(|o| Some(o.id) == b.popover).unwrap();
            assert_eq!(pop.popover, Some(b.id));
            pop.clone()
        };
        let pop = popover(&ds);
        let os = ds.layout.objects.iter_mut();
        os.filter(|o| o.id == pop.id)
            .for_each(|o| o.popover_side = 3);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert_eq!(
            xml.matches("<PopoverObj flags=\"0\" position=\"3\"")
                .count(),
            1,
            "{xml}"
        );
        assert_eq!(paste_layout(&mut ds, d, &xml), 2);
        let new = popover(&ds);
        assert!(new.id != pop.id);
        assert_eq!(new.popover_side, 3);
        assert_eq!(new.bounds.bottom - new.bounds.top, 400.0);
        let bad = xml.replace("position=\"3\"", "position=\"9\"");
        assert_eq!(paste_layout(&mut ds, d, &bad), 2);
        assert_eq!(popover(&ds).popover_side, 0);
    }

    /// APP-09 v1.4 §2.8–2.9 (B29, B31): a popover's title, options and
    /// objects are copied inside `<PopoverObj>`, a bar's segments and
    /// orientation in `<ButtonBarObj>`, and pasted back; an object of
    /// another kind is left out alone. Duplicate and Delete take them all.
    #[test]
    fn popover_contents_and_bars_in_the_xml() {
        use fmp12::layouts::{Bounds, LayoutObject, kind};
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let had = ds.layout.objects.len();
        ds.set_place(egui::pos2(100.0, 250.0));
        ds.insert_now(crate::design::Tool::PopoverButton);
        let pb = ds.selection()[0];
        // In the popover (131, 65): a vertical bar, a merge field, a portal.
        ds.set_place(egui::pos2(141.0, 105.0));
        let pop = ds.layout.objects.iter().find(|o| o.id == pb).unwrap();
        let pop = pop.popover.unwrap();
        ds.layout
            .objects
            .iter_mut()
            .filter(|o| o.id == pop)
            .for_each(|o| (o.bounds.right, o.flags) = (o.bounds.right + 100.0, 2));
        ds.insert_now(crate::design::Tool::ButtonBar);
        let bar = ds.selection()[0];
        let seg = ds.layout.objects.iter().find(|o| o.parent == Some(bar));
        let seg = seg.unwrap().id;
        for o in ds.layout.objects.iter_mut().filter(|o| o.id == bar) {
            assert_eq!(o.parent, Some(pop));
            (o.flags, o.selected) = (1, Some(seg));
        }
        for o in (ds.layout.objects.iter_mut()).filter(|o| o.parent == Some(bar)) {
            o.label = Some(fmp12::save::text_literal_tokens("Segment"));
            o.text = Some("Segment".into());
        }
        let name = d.db.tables.iter().find(|t| t.name == "Clients");
        let name = name.map_or("Name".into(), |t| t.fields[0].name.clone());
        for (id, kind, top) in [(9001, kind::TEXT, 184.0), (9002, kind::PORTAL, 220.0)] {
            let bounds = Bounds {
                top,
                left: 89.0,
                bottom: top + 23.0,
                right: 147.0,
            };
            ds.layout.objects.push(LayoutObject {
                id,
                kind,
                bounds,
                parent: Some(pop),
                text: (kind == kind::TEXT).then(|| format!("<<{name}>>")),
                text_flags: (kind == kind::TEXT).then_some(8),
                portal: (kind == kind::PORTAL).then_some((1, 3, 1)),
                ..Default::default()
            });
        }
        ds.select([pb]);
        // Button, popover, bar, 3 segments, text, portal.
        let n = ds.layout.objects.len();
        assert_eq!(n, had + 8);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("no {s} in {xml}"));
        let button = at("<PopoverButtonObj buttonFlags=\"0\" key=");
        let popover = at("<PopoverObj flags=\"2\" position=\"0\" key=");
        assert!(button < at("<TitleCalc>") && at("<TitleCalc>") < popover);
        let bars = at("<ButtonBarObj flags=\"1\">");
        assert!(popover < bars && bars < at("</PopoverObj>"));
        assert!(popover < at("<Bounds top=\"184\" left=\"89\" bottom=\"207\" right=\"147\">"));
        // As FileMaker titles it.
        let xml = xml.replace("[\"Popover\"]", "[\"Titre\"]");
        // The new objects of a paste: the portal is not pasted (🔸).
        let made = |ds: &crate::design::Designer, new: usize, d: &crate::Doc| {
            let os = &ds.layout.objects;
            let pb = os.iter().find(|o| o.id == ds.selection()[0]).unwrap();
            let pop = os.iter().find(|o| Some(o.id) == pb.popover).unwrap();
            assert_eq!((pop.popover, pop.flags), (Some(pb.id), 2));
            let inside: Vec<_> = os.iter().filter(|o| o.parent == Some(pop.id)).collect();
            assert_eq!(inside.len(), new);
            let text = inside.iter().find(|o| o.kind == kind::TEXT).unwrap();
            assert_eq!((text.bounds.top, text.bounds.left), (184.0, 89.0));
            assert_eq!(text.text_flags, Some(8));
            let bar = inside.iter().find(|o| o.kind == kind::BUTTON_BAR).unwrap();
            assert_eq!(bar.flags, 1);
            let segs: Vec<_> = os.iter().filter(|o| o.parent == Some(bar.id)).collect();
            assert_eq!(segs.len(), 3);
            assert!(segs.iter().all(|s| s.text.is_some()));
            let title = pop.label.as_ref().unwrap();
            let title = d.db.eval_tokens(title, 1, 1, None).to_text();
            let picked = bar.selected.map(|s| segs.iter().any(|o| o.id == s));
            (title, picked)
        };
        assert_eq!(paste_layout(&mut ds, d, &xml), 7);
        assert_eq!(made(&ds, 2, d), ("Titre".into(), None));
        let ids: std::collections::BTreeSet<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(ids.len(), n + 7);
        ds.undo();
        assert_eq!(ds.layout.objects.len(), n);
        // BaseCraft's own copies have everything, the active segment too.
        ds.select([pb]);
        ds.duplicate();
        assert_eq!(ds.layout.objects.len(), n + 8);
        assert_eq!(made(&ds, 3, d), ("Popover".into(), Some(true)));
        ds.delete_selection();
        assert_eq!(ds.layout.objects.len(), n);
        ds.select([pb]);
        ds.delete_selection();
        assert_eq!(ds.layout.objects.len(), had);
    }

    /// APP-09 v1.4 §2.8–2.9: a snippet laid out as FileMaker's (no
    /// `Options`, no BaseCraft element), with a popover button as a
    /// segment; a popover with no button is left out.
    #[test]
    fn filemaker_popover_pasted() {
        use fmp12::layouts::kind;
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let had: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        let b = |t: i32, l: i32, b: i32, r: i32| {
            format!(r#"<Bounds top="{t}" left="{l}" bottom="{b}" right="{r}"></Bounds>"#)
        };
        let popover = |key: u32, button: u32, inside: &str| {
            format!(
                r#"<Object type="Popover" key="{key}">{}<Styles></Styles><TitleCalc><Calculation>"Titre"</Calculation></TitleCalc><PopoverObj flags="0" position="1" key="{button}">{inside}</PopoverObj></Object>"#,
                b(308, 621, 708, 911)
            )
        };
        let button = |key: u32, at: String, p: String| {
            format!(
                r#"<Object type="PopoverButton" key="{key}">{at}<TextObj flags="0"></TextObj><PopoverButtonObj buttonFlags="0" key="9" iconSize="16" displayType="0">{p}</PopoverButtonObj></Object>"#
            )
        };
        let text = format!(
            r#"<Object type="Text" key="3">{}</Object>"#,
            b(184, 89, 207, 147)
        );
        let bar = format!(
            r#"<Object type="ButtonBar" key="4">{}<ButtonBarObj flags="1">{}<Object type="Button" key="7">{}</Object></ButtonBarObj></Object>"#,
            b(277, 450, 365, 550),
            button(5, b(1, 1, 44, 99), popover(6, 5, "")),
            b(44, 1, 87, 99),
        );
        let xml = format!(
            r#"<fmxmlsnippet type="LayoutObjectList"><Layout>{}{bar}{}</Layout></fmxmlsnippet>"#,
            button(1, b(493, 590, 523, 610), popover(2, 1, &text)),
            popover(8, 1, ""),
        );
        // Two buttons with their popovers, the text, the bar, its button.
        assert_eq!(paste_layout(&mut ds, d, &xml), 7);
        let os = &ds.layout.objects;
        let new = |k: u64| -> Vec<_> {
            let new = os.iter().filter(|o| !had.contains(&o.id));
            new.filter(|o| o.kind == k).collect()
        };
        let (pops, bars) = (new(kind::POPOVER), new(kind::BUTTON_BAR));
        assert_eq!((pops.len(), bars.len(), bars[0].flags), (2, 1, 1));
        let text = new(kind::TEXT)[0];
        let holder = pops.iter().find(|p| text.parent == Some(p.id)).unwrap();
        assert_eq!((text.bounds.top, text.bounds.left), (184.0, 89.0));
        assert_eq!((holder.popover_side, holder.bounds.left), (1, 621.0));
        for b in new(kind::POPOVER_BUTTON) {
            let p = pops.iter().find(|p| Some(p.id) == b.popover).unwrap();
            assert_eq!(p.popover, Some(b.id));
            assert_eq!(b.parent.is_none(), p.id == holder.id);
            assert!(b.parent.is_none() || b.parent == Some(bars[0].id));
        }
    }

    /// Hand-made snippets: popover buttons in one another as deep as the XML
    /// reader goes, numbers past what a layout holds, an empty bar.
    #[test]
    fn odd_popovers_and_bars() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let wrap = |s: &str| {
            format!(r#"<fmxmlsnippet type="LayoutObjectList"><Layout>{s}</Layout></fmxmlsnippet>"#)
        };
        for kind in ["PopoverButton", "Popover"] {
            let open = format!(r#"<Object type="{kind}" key="1"><PopoverObj>"#);
            let deep = open.repeat(490) + &"</PopoverObj></Object>".repeat(490);
            let xml = format!(r#"<Object type="PopoverButton" key="1">{deep}</Object>"#);
            // The button and its popover; what is in the popover is not one.
            assert_eq!(paste_layout(&mut ds, d, &wrap(&xml)), 2, "{kind}");
        }
        let b = r#"<Bounds top="1e300" left="-1e300" bottom="NaN" right="inf"/>"#;
        let max = u64::MAX;
        let xml = format!(
            r#"<Object type="ButtonBar" key="4">{b}<ButtonBarObj flags="{max}"/></Object><Object type="PopoverButton" key="1">{b}<PopoverButtonObj><Object type="Popover" key="2">{b}<PopoverObj flags="{max}" position="{max}" key="1"/></Object></PopoverButtonObj></Object>"#
        );
        assert_eq!(paste_layout(&mut ds, d, &wrap(&xml)), 3);
        for o in &ds.layout.objects {
            let b = &o.bounds;
            let sides = [b.top, b.left, b.bottom, b.right];
            assert!(sides.iter().all(|v| v.abs() <= 32_767.0), "{b:?}");
        }
    }

    /// LAY-09 v1.4 §2.4, v1.5 §2.5 (P06): a text object pasted as layout
    /// XML without `<TextObj flags="8">` is stored as given, bit 08 clear,
    /// and is drawn literally; with it, `{{NuméroPage}}` is stored as
    /// `{{1015}}`, the bit kept, and prints the page number. Copied back
    /// (P05), it is `<TextObj flags="8">` with the symbol by name; saved,
    /// 7.1 keeps each object's bit.
    #[test]
    fn pasted_page_symbol_follows_the_flag() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let to = (ds.layout.table_occurrence & 0xFFF) as u32;
        let mut paste_one = |tag: &str| {
            let xml = format!(
                "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Text\"><Bounds top=\"0\" left=\"0\" bottom=\"20\" right=\"120\"/><Text><StyledText><Data>S {{{{NuméroPage}}}}</Data></StyledText></Text>{tag}</Object></Layout></fmxmlsnippet>"
            );
            let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
            assert_eq!(paste_layout(&mut ds, d, &xml), 1);
            ds.layout
                .objects
                .iter()
                .find(|o| !before.contains(&o.id))
                .cloned()
                .unwrap()
        };
        let shown = |o: &fmp12::layouts::LayoutObject| {
            let text = o.text.clone().unwrap();
            if !o.live_text() {
                return text;
            }
            calc::functions::set_page(7, Some(9));
            let s = print::symbols(&d.db, &text, to, None, None);
            calc::functions::set_page(0, None);
            s
        };
        for tag in ["", "<TextObj flags=\"0\"/>"] {
            let o = paste_one(tag);
            assert_eq!(o.text.as_deref(), Some("S {{NuméroPage}}"));
            assert_eq!(o.text_flags, Some(0));
            assert_eq!(shown(&o), "S {{NuméroPage}}");
        }
        let live = paste_one("<TextObj flags=\"8\"/>");
        assert_eq!(live.text.as_deref(), Some("S {{1015}}"));
        assert_eq!(live.text_flags, Some(8));
        assert_eq!(shown(&live), "S 7");
        // P05: copied back.
        ds.select([live.id]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains("<TextObj flags=\"8\">"), "{xml}");
        assert!(xml.contains("S {{PageNumber}}"), "{xml}");
        // Saved: 7.1 as pasted.
        let f = fmp12::File::from_bytes(layout_bytes(&ds, d).unwrap()).unwrap();
        let saved = fmp12::layouts::layouts(&f)
            .unwrap()
            .into_iter()
            .find(|l| l.id == ds.layout.id)
            .unwrap();
        let mut bits: Vec<_> = saved
            .objects
            .iter()
            .filter_map(|o| Some((o.text.clone()?, o.text_flags?)))
            .filter(|(t, _)| t.starts_with("S {{"))
            .map(|(t, f)| (t, f & 8))
            .collect();
        bits.sort();
        let want = [
            ("S {{1015}}", 8),
            ("S {{NuméroPage}}", 0),
            ("S {{NuméroPage}}", 0),
        ];
        assert_eq!(bits, want.map(|(t, f)| (t.to_string(), f)));
    }

    /// LAY-02 v1.13 §2.11, v1.15 §2.11.1: a field's *Données* options
    /// copied as `<Object>` › `Bounds`, `FieldObj` (seven attributes;
    /// `Name`, `ExtendedAttributes`, `Styles`, `PlaceholderText`, `DDRInfo`),
    /// then pasted back: the same options, Quick Find off included (X40:
    /// paste keeps all of 8.1).
    #[test]
    fn layout_field_options() {
        use fmp12::layouts::field_flags as ff;
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let names = fmp12::calc::FileNames::load(&d.file).unwrap();
        let ph = fmp12::calc::compile("\"ph\"", 0, &names).unwrap().tokens;
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.style_raw = fmp12::theme::with_object_type(&o.style_raw, 61);
        o.field_flags = 32;
        o.set_scroll_bar(true);
        o.set_placeholder(Some(ph.clone()));
        o.field_flags |= ff::FO_SELECT_ALL | ff::NO_QUICK_FIND;
        o.input_method = Some(131);
        o.keyboard = Some(5);
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        let flags = 32 | 0x100 | 0x2 | 0x8000 | 0x2_0000;
        let want = format!(
            "<FieldObj numOfReps=\"1\" flags=\"{flags}\" inputMode=\"131\" keyboardType=\"5\" displayType=\"0\" quickFind=\"0\" pictFormat=\"0\">"
        );
        assert!(xml.contains(&want), "{xml}");
        assert!(xml.contains("<PlaceholderText findMode=\"True\">"), "{xml}");
        // The children, in order.
        let at = |tag: &str| xml.find(tag).unwrap_or_else(|| panic!("{tag}: {xml}"));
        let order = [
            "<Bounds ",
            "<FieldObj ",
            "<Name>",
            "<ExtendedAttributes",
            "<Styles>",
            "<FullCSS>",
            "<ThemeName>",
            "<PlaceholderText ",
            "<![CDATA[\"ph\"]]>",
            "<DDRInfo>",
            "<Field name=",
        ];
        assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{xml}");
        let obj = &xml[xml.find("<Object ").unwrap()..];
        assert!(
            !obj.contains("<UUID>") && !obj.contains("<LocalCSS"),
            "{obj}"
        );
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = ds
            .layout
            .objects
            .iter()
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!(n.field_flags, flags);
        assert_ne!(n.field_flags & ff::NO_QUICK_FIND, 0);
        assert_eq!((n.input_method, n.keyboard), (Some(131), Some(5)));
        assert_eq!(n.placeholder.as_deref(), Some(&ph[..]));
        let st = fmp12::theme::ObjectStyle::parse(&n.style_raw);
        assert_eq!(st.object_type, 68);
    }

    /// Object 100 copied, its `<FieldObj …>` start tag replaced by `tag`
    /// and `ph` put before `<DDRInfo>`, pasted: the new object and its
    /// copy.
    fn pasted_field(tag: &str, ph: &str) -> (fmp12::layouts::LayoutObject, String) {
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        let a = xml.find("<FieldObj ").unwrap();
        let b = a + xml[a..].find('>').unwrap() + 1;
        let xml = format!("{}{tag}{}", &xml[..a], &xml[b..])
            .replace("<DDRInfo>", &format!("{ph}<DDRInfo>"));
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1, "{xml}");
        let n = ds
            .layout
            .objects
            .iter()
            .find(|o| !before.contains(&o.id))
            .unwrap()
            .clone();
        ds.select([n.id]);
        copy_layout(&ds, d, None).unwrap();
        (n, snippet(None).unwrap())
    }

    /// LAY-02 v1.15 X40: 8.1, 8.4, 8.7 and the placeholder kept; copied
    /// back identical.
    #[test]
    fn x40_paste_keeps_the_options() {
        let _one = ONE.lock();
        let tag = "<FieldObj numOfReps=\"1\" flags=\"131170\" inputMode=\"130\" keyboardType=\"5\" displayType=\"0\" quickFind=\"1\" pictFormat=\"0\">";
        let ph = "<PlaceholderText findMode=\"True\"><Calculation><![CDATA[\"ph\"]]></Calculation></PlaceholderText>";
        let (n, back) = pasted_field(tag, ph);
        assert_eq!(
            (n.field_flags, n.input_method, n.keyboard),
            (131_170, Some(130), Some(5))
        );
        assert!(n.placeholder.is_some());
        assert!(back.contains(tag), "{back}");
        assert!(
            back.contains("<PlaceholderText findMode=\"True\">")
                && back.contains("<![CDATA[\"ph\"]]>"),
            "{back}"
        );
    }

    /// LAY-02 v1.15 X41: the placeholder bits follow `<PlaceholderText>`:
    /// `flags="32"` with `findMode="False"` is 196640; a plain-text
    /// calculation is copied back as CDATA.
    #[test]
    fn x41_placeholder_bits_follow_the_element() {
        let _one = ONE.lock();
        let tag = "<FieldObj flags=\"32\">";
        let ph = "<PlaceholderText findMode=\"False\"><Calculation>\"p2\"</Calculation></PlaceholderText>";
        let (n, back) = pasted_field(tag, ph);
        assert_eq!(n.field_flags, 196_640);
        assert!(!n.placeholder_in_find());
        assert!(
            back.contains("<PlaceholderText findMode=\"False\">")
                && back.contains("<![CDATA[\"p2\"]]>"),
            "{back}"
        );
        // Bits given without the element: dropped.
        let (n, _) = pasted_field("<FieldObj flags=\"196640\">", "");
        assert_eq!(n.field_flags, 32);
    }

    /// LAY-02 v1.19 X47: *Défini par calcul* copied as `CanEntryCalc`, a
    /// child of `Object` after `</FieldObj>`; pasted back, the same
    /// calculation and 8.1 = `0x1000024`.
    #[test]
    fn x47_entry_calc_after_field_obj() {
        use fmstore::layouts::FieldEntry;
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let names = fmp12::calc::FileNames::load(&d.file).unwrap();
        let e = fmp12::calc::compile("$$e = 1", 0, &names).unwrap().tokens;
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.field_flags = FieldEntry::Calculated.store(32, false);
        o.entry_calc = Some(e.clone());
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains(" flags=\"16777252\" "), "{xml}");
        let flat: String = xml.split_whitespace().collect::<Vec<_>>().join(" ");
        let flat = flat.replace("> <", "><");
        let want = "</FieldObj><CanEntryCalc><Calculation><![CDATA[$$e = 1]]></Calculation></CanEntryCalc></Object>";
        assert!(flat.contains(want), "{xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = (ds.layout.objects.iter())
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!(n.field_flags, 0x100_0024);
        assert_eq!(n.entry_calc.as_deref(), Some(&e[..]));
    }

    /// LAY-02 v1.21 E01: *Défini par calcul* in Find mode, 8.1 =
    /// 33554480 (`0x2000030`) and `$$f = 1`, copied and pasted back with
    /// that 8.1 and one `CanEntryCalc`.
    #[test]
    fn e01_find_entry_calc_round_trip() {
        use fmstore::layouts::FieldEntry;
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let names = fmp12::calc::FileNames::load(&d.file).unwrap();
        let e = fmp12::calc::compile("$$f = 1", 0, &names).unwrap().tokens;
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.field_flags = FieldEntry::Calculated.store(32, true);
        assert_eq!(o.field_flags, 33_554_480);
        o.entry_calc = Some(e.clone());
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains(" flags=\"33554480\" "), "{xml}");
        assert_eq!(xml.matches("<CanEntryCalc>").count(), 1, "{xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = (ds.layout.objects.iter())
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!(n.field_flags, 33_554_480);
        assert_eq!(n.entry_calc.as_deref(), Some(&e[..]));
        assert_eq!(FieldEntry::of(n.field_flags, true), FieldEntry::Calculated);
        assert!(FieldEntry::calculated(n.field_flags));
    }

    /// LAY-02 v1.22 E10–E11: *Défini par calcul* in both modes, 8.1 =
    /// 50331668 (`0x3000014`), shares one calculation: copied back with one
    /// `CanEntryCalc`; pasted with two (`$$f = 1`, `$$g = 1`), the last is
    /// kept.
    #[test]
    fn e10_e11_both_modes_one_entry_calc() {
        use fmstore::layouts::FieldEntry;
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let names = fmp12::calc::FileNames::load(&d.file).unwrap();
        let f = fmp12::calc::compile("$$f = 1", 0, &names).unwrap().tokens;
        let g = fmp12::calc::compile("$$g = 1", 0, &names).unwrap().tokens;
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        let both = FieldEntry::Calculated.store(FieldEntry::Calculated.store(0, false), true);
        assert_eq!(both, 0x300_0014);
        o.field_flags = 50_331_668;
        o.entry_calc = Some(f.clone());
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(xml.contains(" flags=\"50331668\" "), "{xml}");
        assert_eq!(xml.matches("<CanEntryCalc>").count(), 1, "{xml}");
        let paste = |ds: &mut crate::design::Designer, xml: &str| {
            let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
            assert_eq!(paste_layout(ds, d, xml), 1);
            (ds.layout.objects.iter())
                .find(|o| !before.contains(&o.id))
                .unwrap()
                .clone()
        };
        // E10: unchanged.
        let n = paste(&mut ds, &xml);
        assert_eq!(n.field_flags, 50_331_668);
        assert_eq!(n.entry_calc.as_deref(), Some(&f[..]));
        for find in [false, true] {
            assert_eq!(FieldEntry::of(n.field_flags, find), FieldEntry::Calculated);
        }
        // E11: two elements, the last kept.
        let one =
            &xml[xml.find("<CanEntryCalc>").unwrap()..xml.find("</CanEntryCalc>").unwrap() + 15];
        let two = format!("{one}{}", one.replace("$$f", "$$g"));
        let n = paste(&mut ds, &xml.replace(one, &two));
        assert_eq!(n.entry_calc.as_deref(), Some(&g[..]));
    }

    /// LAY-02 v1.15 X42: without `flags`, `inputMode`, `keyboardType`:
    /// 32, 0, 1.
    #[test]
    fn x42_defaults_when_absent() {
        let _one = ONE.lock();
        let (n, back) = pasted_field("<FieldObj>", "");
        assert_eq!(
            (n.field_flags, n.input_method, n.keyboard),
            (32, Some(0), Some(1))
        );
        assert!(back.contains(" flags=\"32\" inputMode=\"0\" keyboardType=\"1\" "));
    }

    /// LAY-02 v1.15 X43: `flags="288"` with each control style: 5.3 = 68
    /// for the edit box only; the bit kept on all.
    #[test]
    fn x43_scroll_bar_style_by_control() {
        let _one = ONE.lock();
        for (display, want) in [(0, 68), (1, 61), (2, 63), (3, 64), (4, 65), (6, 61)] {
            let tag = format!("<FieldObj flags=\"288\" displayType=\"{display}\">");
            let (n, _) = pasted_field(&tag, "");
            let st = fmp12::theme::ObjectStyle::parse(&n.style_raw);
            assert_eq!(
                (n.display, st.object_type, n.field_flags),
                (display, want, 288),
                "control style {display}"
            );
        }
    }

    /// LAY-02 v1.17 §2.11.2: a field's value list copied as
    /// `<ValueList>name</ValueList>` after `ExtendedAttributes` and
    /// `<ValueList name id>` in `DDRInfo`; pasted back, the same list.
    #[test]
    fn layout_field_value_list() {
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let vl =
            d.db.value_lists
                .iter()
                .find(|v| v.name == "Sizes")
                .unwrap()
                .id;
        let mut ds = crate::design::Designer::new(d, app.layout);
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 102).unwrap();
        o.display = 1;
        o.value_list = Some(vl);
        ds.select([102]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        let at = |tag: &str| xml.find(tag).unwrap_or_else(|| panic!("{tag}: {xml}"));
        let inside = format!("<ValueList name=\"Sizes\" id=\"{vl}\">");
        assert!(at("<ExtendedAttributes") < at("<ValueList>Sizes</ValueList>"));
        assert!(at("<ValueList>Sizes</ValueList>") < at("<Styles>"));
        assert!(at("<DDRInfo>") < at(&inside), "{xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = ds
            .layout
            .objects
            .iter()
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!((n.display, n.value_list), (1, Some(vl)));
    }

    /// LAY-04 v1.2 §2.6: a field's override blocks (a hover text colour,
    /// a droptarget fill) copied as `LocalCSS` rules and pasted back: the
    /// same blocks.
    #[test]
    fn layout_local_css() {
        use fmstore::layouts::{PROP_FILL, PROP_TEXT_COLOR, Prop};
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let mut st = fmstore::themes::ObjectStyle::default_for(fmstore::themes::CLASS_FIELD);
        let red = Prop::Color([1.0, 0.0, 0.0, 1.0]);
        st.states
            .entry((3, 2))
            .or_default()
            .insert(PROP_TEXT_COLOR, red.clone());
        st.states.entry((2, 15)).or_default().insert(PROP_FILL, red);
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.style_raw = st.encode().encode();
        let want = fmp12::theme::ObjectStyle::parse(&o.style_raw).local;
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(
            xml.contains(
                "self:hover .text
{
	color: rgba(100%,0%,0%,1);"
            ),
            "{xml}"
        );
        assert!(xml.contains("self:droptarget .inner_border"), "{xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = ds
            .layout
            .objects
            .iter()
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!(fmp12::theme::ObjectStyle::parse(&n.style_raw).local, want);
    }

    /// LAY-08 v1.3 §2.8 (R40–R42): shadows are copied as `box-shadow`, the
    /// outer one on `.self`, the inner one on `.inner_border`, beside the
    /// other overrides and the rotation, and pasted back the same.
    #[test]
    fn overrides_copied_beside_a_shadow() {
        use crate::look::HOVER;
        use fmp12::theme::{INNER_BORDER, Length, NORMAL, ObjectStyle, Rgba};
        use fmp12::theme::{SELF, Unit, Value, prop, with_local_prop};
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let pt = |value| Length {
            value,
            unit: Unit::Pt,
        };
        let red = Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let shadow = |inset, by, blur, a| Value::Shadow {
            inset,
            color: Rgba { r: 0.0, a, ..red },
            x: pt(by),
            y: pt(by),
            blur: pt(blur),
            spread: pt(0.0),
        };
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        for (id, v) in [
            (prop::BACKGROUND_COLOR, Value::Color(red)),
            (prop::BOX_SHADOW, shadow(false, 5.0, 10.0, 0.5)),
            (613, Value::Enum(2700)),
        ] {
            o.style_raw = with_local_prop(&o.style_raw, SELF, NORMAL, id, Some(&v));
        }
        for (part, state, v) in [
            (INNER_BORDER, NORMAL, shadow(true, 0.0, 0.0, 1.0)),
            (SELF, HOVER, Value::None),
        ] {
            o.style_raw = with_local_prop(&o.style_raw, part, state, prop::BOX_SHADOW, Some(&v));
        }
        let want = ObjectStyle::parse(&o.style_raw).local;
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        for css in [
            "\tbox-shadow: 5pt 5pt 10pt 0pt rgba(0%,0%,0%,0.5);\n",
            "self:normal .inner_border\n{\n\tbox-shadow: inset 0pt 0pt 0pt 0pt rgba(0%,0%,0%,1);\n}",
            "self:hover .self\n{\n\tbox-shadow: none;\n}",
        ] {
            assert!(xml.contains(css), "{css}: {xml}");
        }
        assert!(
            xml.contains("background-color: rgba(100%,0%,0%,1);"),
            "{xml}"
        );
        assert!(xml.contains("rotation=\"2700\""), "{xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let mut objects = ds.layout.objects.iter();
        let n = objects.find(|o| !before.contains(&o.id)).unwrap();
        assert_eq!(ObjectStyle::parse(&n.style_raw).local, want);
    }

    /// LAY-04 v1.2 §2.6 with LAY-02 v1.15 §2.11.1: a field with a normal
    /// and a hover override is copied with `LocalCSS` first in `FieldObj` ›
    /// `Styles` (`FullCSS` empty) and pasted back with the same blocks; a
    /// field without overrides has no `LocalCSS`.
    #[test]
    fn layout_field_local_css_in_styles() {
        use fmstore::layouts::{PROP_FILL, PROP_TEXT_COLOR, Prop};
        let _one = ONE.lock();
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let mut st = fmstore::themes::ObjectStyle::default_for(fmstore::themes::CLASS_FIELD);
        let red = Prop::Color([1.0, 0.0, 0.0, 1.0]);
        let blue = Prop::Color([0.0, 0.0, 1.0, 1.0]);
        st.local.insert(PROP_FILL, blue);
        st.states
            .entry((3, 2))
            .or_default()
            .insert(PROP_TEXT_COLOR, red);
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 100).unwrap();
        o.style_raw = st.encode().encode();
        let want = fmp12::theme::ObjectStyle::parse(&o.style_raw).local;
        ds.select([100]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        let at = |tag: &str| xml.find(tag).unwrap_or_else(|| panic!("{tag}: {xml}"));
        assert!(at("<Styles>") < at("<LocalCSS ") && at("<LocalCSS ") < at("<FullCSS"));
        assert!(xml.contains("self:hover .text"), "{xml}");
        let full = &xml[at("<FullCSS")..at("</FullCSS>")];
        assert!(!full.contains("self"), "FullCSS empty: {xml}");
        let before: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(paste_layout(&mut ds, d, &xml), 1);
        let n = ds
            .layout
            .objects
            .iter()
            .find(|o| !before.contains(&o.id))
            .unwrap();
        assert_eq!(fmp12::theme::ObjectStyle::parse(&n.style_raw).local, want);
        // Without overrides: exactly the v1.15 form.
        ds.select([101]);
        copy_layout(&ds, d, None).unwrap();
        let xml = snippet(None).unwrap();
        assert!(!xml.contains("LocalCSS"), "{xml}");
    }

    /// IO-08 on Windows' real clipboard: a `Mac-XMSC` payload written
    /// with its text reads back byte for byte. Ignored by default: it
    /// replaces the desktop's clipboard, and a CI runner may have no
    /// interactive session (`cargo test -p basecraft real_clipboard --
    /// --ignored`).
    #[cfg(windows)]
    #[test]
    #[ignore = "uses the desktop's clipboard"]
    fn real_clipboard() {
        let xml = "<Script id=\"1\" name=\"S1\"></Script>";
        let data = fc::encode(Kind::Scripts, xml);
        let text = fc::snippet(Kind::Scripts, xml);
        assert!(Os.set(Kind::Scripts, &data, &text));
        assert_eq!(Os.get(), Some((data.clone(), true)));
        assert_eq!(clipboard_win::get_clipboard_string().unwrap(), text);
        let (t, x) = fc::decode(&data).unwrap();
        assert_eq!((t.as_str(), x), ("FMObjectList", text));
    }

    /// LOC-01 v1.3 FL11: what a pasted formula reads as in fr-FR and en-US.
    #[test]
    fn pasted_formulas_in_the_active_locale() {
        let (fr, en) = (calc::value::preset(24), calc::value::preset(0));
        assert!(parses_in("1,5 + 0", fr, &|_| None));
        assert!(parses_in("Date ( 1 ; 2 ; 2019 )", fr, &|_| None));
        assert!(!parses_in("1.5 + 0", fr, &|_| None));
        assert!(!parses_in("Date ( 1 , 2 , 2019 )", fr, &|_| None));
        assert!(parses_in("1.5 + 0", en, &|_| None));
        assert!(!parses_in("1,5 + 0", en, &|_| None));
    }
}
