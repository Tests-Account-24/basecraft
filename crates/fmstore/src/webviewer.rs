//! NET-05 v1.0: the Web Viewer (local content only). No network code:
//! this module only models what the host's browser engine is told.
//!
//! - §2.1 [`Options`]: the options word, 11.3 of a `WEBV` object
//!   ([`crate::layouts::Object::web_options`]); [`set_web_options`]
//!   rewrites it, keeping 11.1 / 11.2 and every bit it is not asked to
//!   change. « Encoder automatiquement l'URL » is the inverted bit
//!   [`NO_URL_ENCODING`]; [`ALWAYS`] is always set.
//! - §2.2 [`resolve`]: an address to the [`Page`] loaded. A `data:` URL
//!   becomes a local file served from
//!   `http://localfm.assets/<file>/<32 hex>/LocalThumbs/<2>/<2>/<8>/<8>/<8>/<4>/data.<ext>`
//!   (🔸 the hash: MD5 of the file name for the first part, MD5 of the
//!   decoded body for the rest; `htm` for `text/html`, else `txt` 🔸);
//!   `file:`, `http(s):` and `about:` are kept as given (after
//!   [`encode_url`]); empty is `about:blank`; any other scheme (or a
//!   `data:` URL without a comma, 🔸) is ignored.
//! - §2.2 [`encode_url`]: with the option on, `%` and every byte outside
//!   printable ASCII (UTF-8 for « é ») is `%XX`-escaped, so `%25` reaches
//!   the page literally; 🔸 with it off the address is passed as is.
//! - §2.3 *Définir Web Viewer* (146): [`set_web_viewer`] / [`action_of`]
//!   (🔸 storage: the object name in part `0000`, the URL in `0001`, the
//!   [`Action`] code in bytes 22–23); [`Runtime::web_viewer_action`] on a
//!   [`Viewer`] (current page, back and forward history) per object in
//!   [`Runtime::web_viewers`]. `Get ( LastError )` stays 0, an unknown
//!   scheme included; 🔸 an unknown object is 116, *Reset* navigates (it
//!   is pushed on the history) to the object's address.
//! - CAL-21 `source` / `content`: [`Runtime::web_viewer_source`] (the
//!   current page, else the object's address when it is a constant);
//!   `content` is the DOM after the page's scripts ran, which needs the
//!   engine: [`Runtime::web_content`] (🔸 empty by default).
//! - §2.4 [`perform_script`]: what the host calls when the page calls
//!   `FileMaker.PerformScript` / `PerformScriptWithOption`. The host
//!   defines the `FileMaker` object in every page whatever the options.
//!   Without [`JS_SCRIPTS`] nothing happens; else NET-06's
//!   [`crate::fmpurl::run_in`] runs the script (🔸 name without regard to
//!   case, `option` ignored), or [`crate::fmpurl::NO_SCRIPT`] is the alert.

use crate::fmpurl::{NO_SCRIPT, decode_bytes, run_in};
use crate::layouts::{
    Block, OBJ_WEB_VIEWER, Object, Value as Field, WEB_DEFAULT_OPTIONS, WEBV, edit_layout,
    objects_of, read_objects, record_slot, write_object_bytes,
};
use crate::records::RecordError;
use crate::runtime::{self, OBJECT_MISSING, Runtime};
use crate::scripts::{Calc, HAS_CALC, Part, SET_WEB_VIEWER, ScriptError, Step};
use crate::tables::{Author, TableError};
use crate::update::Layout as Storage;

// ---------------------------------------------------------------- §2.1

/// « Autoriser l'interaction avec le contenu du Web Viewer ».
pub const INTERACTION: u64 = 0x0001;
/// « Afficher le contenu en mode Recherche ».
pub const FIND_MODE: u64 = 0x0002;
/// « Afficher la barre de progression ».
pub const PROGRESS_BAR: u64 = 0x0004;
/// « Afficher les messages d'état ».
pub const STATUS_MESSAGES: u64 = 0x0008;
/// Set when « Encoder automatiquement l'URL » is OFF.
pub const NO_URL_ENCODING: u64 = 0x0020;
/// « Autoriser JavaScript à exécuter des scripts FileMaker ».
pub const JS_SCRIPTS: u64 = 0x0040;
/// Always set.
pub const ALWAYS: u64 = 0x8000;

/// One check box of *Configuration de Web Viewer*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebOption {
    Interaction,
    FindMode,
    ProgressBar,
    StatusMessages,
    EncodeUrl,
    JsScripts,
}

impl WebOption {
    fn bit(self) -> u64 {
        match self {
            WebOption::Interaction => INTERACTION,
            WebOption::FindMode => FIND_MODE,
            WebOption::ProgressBar => PROGRESS_BAR,
            WebOption::StatusMessages => STATUS_MESSAGES,
            WebOption::EncodeUrl => NO_URL_ENCODING,
            WebOption::JsScripts => JS_SCRIPTS,
        }
    }
}

/// The options word (`externalFlagSet`), default `0x800D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options(pub u64);

impl Default for Options {
    fn default() -> Self {
        Self(WEB_DEFAULT_OPTIONS)
    }
}

impl Options {
    /// Whether the check box is on (the encoding bit read inverted).
    pub fn get(self, o: WebOption) -> bool {
        (self.0 & o.bit() != 0) != (o == WebOption::EncodeUrl)
    }

    /// Turns the check box on or off; other bits are kept, [`ALWAYS`] set.
    pub fn set(&mut self, o: WebOption, on: bool) {
        if on != (o == WebOption::EncodeUrl) {
            self.0 |= o.bit();
        } else {
            self.0 &= !o.bit();
        }
        self.0 |= ALWAYS;
    }

    /// A web viewer's options; `None` for another object.
    pub fn of(o: &Object) -> Option<Self> {
        o.web_options.map(Self)
    }
}

/// Writes `options` (with [`ALWAYS`]) as 11.3 of web viewer `object`.
pub fn set_web_options(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    options: Options,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    edit_layout(file, layout, who, storage, |m, e| {
        let mut objs = objects_of(m, e)?;
        let slot = record_slot(&mut objs.block, object).ok_or(TableError::NotFound(object))?;
        let mut r = Block::decode(slot).ok_or(ScriptError::Malformed("object record"))?;
        let mut w = r
            .block(11)
            .filter(|w| r.int(1) == Some(OBJ_WEB_VIEWER) && w.int(1) == Some(WEBV))
            .ok_or(TableError::NotFound(object))?;
        w.set(3, Field::Int(options.0 | ALWAYS));
        r.set(11, Field::Bytes(w.encode()));
        *slot = r.encode();
        write_object_bytes(m, e, &objs.block.encode())
    })
}

// ---------------------------------------------------------------- §2.2

pub const ABOUT_BLANK: &str = "about:blank";
/// The local pseudo-host `data:` content is served from.
pub const ASSET_HOST: &str = "http://localfm.assets/";

/// A page the viewer loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// What the engine loads: `GetLayoutObjectAttribute ( ; "source" )`.
    pub source: String,
    /// For a `data:` URL, the decoded body the host writes to the local
    /// file it serves at [`Page::source`].
    pub data: Option<Vec<u8>>,
}

/// With `on` (« Encoder automatiquement l'URL »): `%`, space, `"<>\^`{|}`
/// and every byte outside printable ASCII as `%XX` (UTF-8). 🔸 Off:
/// unchanged.
pub fn encode_url(url: &str, on: bool) -> String {
    if !on {
        return url.to_string();
    }
    let mut out = String::with_capacity(url.len());
    for &b in url.as_bytes() {
        if b.is_ascii_graphic() && !b"%\"<>\\^`{|}".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The page `address` loads in file `file` (its name without extension);
/// `None` when the address is ignored (the previous page stays).
pub fn resolve(address: &str, file: &str, encode: bool) -> Option<Page> {
    let address = address.trim();
    if address.is_empty() {
        return Some(Page {
            source: ABOUT_BLANK.into(),
            data: None,
        });
    }
    let (scheme, rest) = address.split_once(':')?;
    let page = |source| Some(Page { source, data: None });
    match scheme.to_ascii_lowercase().as_str() {
        "file" | "http" | "https" | "about" => page(encode_url(address, encode)),
        "data" => {
            let (meta, body) = rest.split_once(',')?;
            let mime = meta.split(';').next().unwrap_or("").trim();
            let ext = if mime.eq_ignore_ascii_case("text/html") {
                "htm"
            } else {
                "txt"
            };
            let body = decode_bytes(&encode_url(body, encode));
            let h = hex(&crate::containers::md5(&body));
            let source = format!(
                "{ASSET_HOST}{file}/{}/LocalThumbs/{}/{}/{}/{}/{}/{}/data.{ext}",
                hex(&crate::containers::md5(file.as_bytes())),
                &h[..2],
                &h[2..4],
                &h[4..12],
                &h[12..20],
                &h[20..28],
                &h[28..],
            );
            Some(Page {
                source,
                data: Some(body),
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- §2.3

/// *Définir Web Viewer*'s action; any other value is [`Action::Reset`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Reset,
    Reload,
    GoForward,
    GoBack,
    GoToUrl,
}

impl Action {
    /// In code order (🔸 the codes are this crate's).
    pub const ALL: [Action; 5] = [
        Action::Reset,
        Action::Reload,
        Action::GoForward,
        Action::GoBack,
        Action::GoToUrl,
    ];

    pub fn code(self) -> u16 {
        self as u16
    }

    pub fn from_code(c: u16) -> Self {
        Self::ALL.get(usize::from(c)).copied().unwrap_or_default()
    }

    /// The XML name (`GoToURL` …).
    pub fn name(self) -> &'static str {
        ["Reset", "Reload", "GoForward", "GoBack", "GoToURL"][self as usize]
    }

    /// From the XML name; `Back`, `Forward`, `OpenURL` … are `Reset`.
    pub fn from_name(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|a| a.name() == s)
            .unwrap_or_default()
    }
}

/// *Définir Web Viewer* [`object`; `action`; `url` for GoToURL].
pub fn set_web_viewer(object: Calc, action: Action, url: Option<Calc>) -> Step {
    let part = |c| Part {
        calc: Some(c),
        ..Part::default()
    };
    let mut parts = std::collections::BTreeMap::from([(0, part(object))]);
    if let Some(u) = url {
        parts.insert(1, part(u));
    }
    Step {
        code: SET_WEB_VIEWER,
        enabled: true,
        param: action.code(),
        flags: HAS_CALC,
        parts,
        ..Step::default()
    }
}

pub fn action_of(s: &Step) -> Action {
    Action::from_code(s.param)
}

/// One viewer's state: the page shown and its history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Viewer {
    pub back: Vec<Page>,
    pub current: Option<Page>,
    pub forward: Vec<Page>,
    /// Counts loads (reloads included): the host reloads when it changes.
    pub loads: u32,
}

impl Viewer {
    /// Shows `page`, the current one going back in the history.
    pub fn go(&mut self, page: Page) {
        if let Some(c) = self.current.replace(page) {
            self.back.push(c);
        }
        self.forward.clear();
        self.loads += 1;
    }

    /// Applies `action`; `page` is the resolved URL (GoToURL) or the
    /// object's address (Reset), `None` when ignored.
    pub fn apply(&mut self, action: Action, page: Option<Page>) {
        let step = |from: &mut Vec<Page>, to: &mut Vec<Page>, cur: &mut Option<Page>| {
            let Some(p) = from.pop() else { return false };
            to.extend(cur.replace(p));
            true
        };
        let moved = match action {
            Action::Reset | Action::GoToUrl => {
                if let Some(p) = page {
                    self.go(p);
                }
                false
            }
            Action::Reload => true,
            Action::GoBack => step(&mut self.back, &mut self.forward, &mut self.current),
            Action::GoForward => step(&mut self.forward, &mut self.back, &mut self.current),
        };
        if moved {
            self.loads += 1;
        }
    }
}

impl Runtime {
    /// The web viewer named `name` (without regard to case) on `layout`.
    fn web_viewer_named(&self, layout: u32, name: &str) -> Option<Object> {
        let name = name.to_lowercase();
        read_objects(&self.file, layout)
            .ok()?
            .objects
            .into_iter()
            .find(|o| {
                o.kind == OBJ_WEB_VIEWER
                    && self
                        .object_name(layout, o.id)
                        .is_some_and(|n| n.to_lowercase() == name)
            })
    }

    /// *Définir Web Viewer* (§2.3).
    pub(crate) fn set_web_viewer_step(&mut self, step: &Step, calc: &mut dyn runtime::Calc) -> u16 {
        let mut text = |rt: &mut Runtime, f: Option<&Calc>| -> Result<String, u16> {
            match f {
                Some(f) => calc.eval(f, rt).map(|v| calc.text(&v)),
                None => Ok(String::new()),
            }
        };
        let name = match text(self, step.parts.get(&0).and_then(|p| p.calc.as_ref())) {
            Ok(n) => n,
            Err(c) => return c,
        };
        let Some(layout) = self.window().layout else {
            return OBJECT_MISSING;
        };
        let Some(o) = self.web_viewer_named(layout, &name) else {
            return OBJECT_MISSING;
        };
        let action = action_of(step);
        let url = match action {
            Action::GoToUrl => text(self, step.parts.get(&1).and_then(|p| p.calc.as_ref())),
            Action::Reset => text(self, o.address.as_ref()),
            _ => Ok(String::new()),
        };
        match url {
            Ok(u) => self.web_viewer_action(layout, o.id, action, &u),
            Err(c) => c,
        }
    }

    /// Applies `action` to web viewer `object` of `layout` (`url`: the
    /// GoToURL address, or the object's evaluated address for Reset; a
    /// host may call it with Reset when it first shows the viewer).
    /// Returns the error code: 0.
    pub fn web_viewer_action(
        &mut self,
        layout: u32,
        object: u32,
        action: Action,
        url: &str,
    ) -> u16 {
        let encode = read_objects(&self.file, layout)
            .ok()
            .and_then(|o| Options::of(o.get(object)?))
            .unwrap_or_default()
            .get(WebOption::EncodeUrl);
        let page = match action {
            Action::Reset | Action::GoToUrl => resolve(url, &self.file_name(), encode),
            _ => None,
        };
        self.web_viewers
            .entry((layout, object))
            .or_default()
            .apply(action, page);
        0
    }

    /// CAL-21 `source`: the page shown, else the object's address when it
    /// is a constant.
    pub fn web_viewer_source(&self, layout: u32, object: u32) -> Option<String> {
        if let Some(p) = self
            .web_viewers
            .get(&(layout, object))
            .and_then(|v| v.current.as_ref())
        {
            return Some(p.source.clone());
        }
        let objs = read_objects(&self.file, layout).ok()?;
        let o = objs.get(object)?;
        let address = crate::menus::constant_value(o.address.as_ref()?)?;
        let encode = Options::of(o)?.get(WebOption::EncodeUrl);
        Some(resolve(&address, &self.file_name(), encode)?.source)
    }
}

// ---------------------------------------------------------------- §2.4

/// What a `FileMaker.PerformScript…` call from the page did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bridge {
    /// The JavaScript option is off (or not a web viewer): nothing, no
    /// alert.
    Ignored,
    Ran,
    /// An alert (OK): [`NO_SCRIPT`].
    Alert(&'static str),
}

/// `FileMaker.PerformScript ( script , param )` (or
/// `PerformScriptWithOption`, `option` 🔸 ignored) from the page of web
/// viewer `object` on `layout`.
pub fn perform_script(
    rt: &mut Runtime,
    layout: u32,
    object: u32,
    script: &str,
    param: &str,
    _option: Option<&str>,
    calc: &mut dyn runtime::Calc,
) -> Result<Bridge, RecordError> {
    let on = read_objects(&rt.file, layout)
        .ok()
        .and_then(|o| Options::of(o.get(object)?))
        .is_some_and(|o| o.get(WebOption::JsScripts));
    if !on {
        return Ok(Bridge::Ignored);
    }
    Ok(if run_in(rt, script, param, &[], calc)? {
        Bridge::Ran
    } else {
        Bridge::Alert(NO_SCRIPT)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_actions() {
        let mut o = Options::default();
        assert!(o.get(WebOption::EncodeUrl) && !o.get(WebOption::JsScripts));
        o.set(WebOption::JsScripts, true);
        assert_eq!(o.0, 0x804D);
        o.set(WebOption::EncodeUrl, false);
        assert_eq!(o.0, 0x806D);
        assert_eq!(Action::from_name("OpenURL"), Action::Reset);
        assert_eq!(Action::from_code(9), Action::Reset);
        assert_eq!(encode_url("100%25 é", true), "100%2525%20%C3%A9");
    }
}
