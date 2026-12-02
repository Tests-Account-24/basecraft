//! NET-06: `fmp://` URLs on the local application only (`fmp://$/…`).
//!
//! - [`parse`]: `fmp://$/<file>[?script=…&param=…&$var=…]`. The file
//!   name loses an optional `.fmp12`; the query is split on `&`, each
//!   name and value `%XX`-decoded as UTF-8 with `+` kept as `+`. The last
//!   `param` (and `script`) wins; each `$name` is a local of the run, a
//!   `$$name` is ignored, other names too. Any host but `$` is
//!   [`UrlError::UnsupportedHost`]: there is no network code.
//! - [`open_url`]: against a [`UrlHost`] (the application's open files).
//!   A file that is not open gives [`not_found`] (FileMaker does not look
//!   on disk nor in the recent files); without `script=` nothing runs;
//!   without the extended privilege [`URL_PRIVILEGE`] it is
//!   [`NO_PRIVILEGE`]; a script matched without regard to case runs once
//!   with the parameter and the locals, else [`NO_SCRIPT`].
//! - [`run_in`]: the [`Runtime`] glue for [`UrlHost::run_script`], through
//!   [`Runtime::run_with_locals`].
//!
//! Host/OS work, not here: registering the `fmp` scheme with the OS (its
//! open command is the application with the URL as its argument), and
//! the second process the OS launches, which hands the URL to the running
//! application and ends when the URL's alert is closed, or becomes the
//! application when none runs (§2.1). Bringing the file forward
//! ([`Outcome::Front`]) and showing the alert are the host's too.

use std::fmt;

use cal01::Value;

use crate::records::RecordError;
use crate::runtime::{Calc, Runtime};
use crate::scripts::{Kind, read_scripts};

/// The extended privilege « Autoriser les URL à exécuter des scripts
/// FileMaker ». A new file gives it to no privilege set, not even
/// [Accès intégral].
pub const URL_PRIVILEGE: &str = "fmurlscript";
/// §2.3: the privilege is missing.
pub const NO_PRIVILEGE: &str =
    "Vos autorisations d'accès ne vous permettent pas d'effectuer cette opération.";
/// §2.4: no script of that name.
pub const NO_SCRIPT: &str = "Ce script n'existe pas ou a été supprimé.";

/// §2.4: the file is not open.
pub fn not_found(file: &str) -> String {
    format!("Le fichier “{file}” n'a pas pu être ouvert. (Introuvable)")
}

/// A parsed `fmp://$/` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmpUrl {
    /// Without its `.fmp12`.
    pub file: String,
    pub script: Option<String>,
    /// `Get ( ScriptParameter )`; empty without `param=`.
    pub param: String,
    /// `$name` (with its `$`) and value, in URL order.
    pub locals: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    /// Not an `fmp://` URL.
    NotFmp,
    /// A host other than `$` (remote hosts are out of scope).
    UnsupportedHost(String),
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UrlError::NotFmp => f.write_str("not an fmp:// URL"),
            UrlError::UnsupportedHost(h) => {
                write!(
                    f,
                    "unsupported fmp:// host “{h}”: only $ (local) is supported"
                )
            }
        }
    }
}

impl std::error::Error for UrlError {}

/// `%XX` decoded as UTF-8 (invalid bytes become U+FFFD); `+` and a bad
/// `%` sequence stay as they are.
fn decode(s: &str) -> String {
    String::from_utf8_lossy(&decode_bytes(s)).into_owned()
}

/// `%XX` decoded to bytes; `+` and a bad `%` sequence stay as they are.
pub(crate) fn decode_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit));
        match hex {
            Some(h) if b[i] == b'%' => {
                let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                out.push(digit(h[0]) << 4 | digit(h[1]));
                i += 3;
            }
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

/// Parses `url` (§2.2).
pub fn parse(url: &str) -> Result<FmpUrl, UrlError> {
    let rest = url
        .get(..6)
        .filter(|s| s.eq_ignore_ascii_case("fmp://"))
        .map(|_| &url[6..])
        .ok_or(UrlError::NotFmp)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, file) = path.split_once('/').unwrap_or((path, ""));
    if host != "$" {
        return Err(UrlError::UnsupportedHost(decode(host)));
    }
    let mut file = decode(file);
    let stem = file.len().saturating_sub(6);
    if stem > 0
        && file
            .get(stem..)
            .is_some_and(|e| e.eq_ignore_ascii_case(".fmp12"))
    {
        file.truncate(stem);
    }
    let mut u = FmpUrl {
        file,
        script: None,
        param: String::new(),
        locals: Vec::new(),
    };
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let (k, v) = (decode(k), decode(v));
        match k.as_str() {
            "script" => u.script = Some(v),
            "param" => u.param = v,
            _ if k.starts_with("$$") => {}
            _ if k.len() > 1 && k.starts_with('$') => u.locals.push((k, v)),
            _ => {}
        }
    }
    Ok(u)
}

/// The application side: its open files, by name without extension.
pub trait UrlHost {
    fn is_open(&self, file: &str) -> bool;
    /// The names of the file's scripts.
    fn script_names(&self, file: &str) -> Vec<String>;
    /// Whether the current account's privilege set has the extended
    /// privilege `privilege` in that file.
    fn has_privilege(&self, file: &str, privilege: &str) -> bool;
    /// Runs `script` (a name from [`UrlHost::script_names`]) once in the
    /// file's current window, with `param` and the `$` locals.
    fn run_script(&mut self, file: &str, script: &str, param: &str, locals: &[(String, String)]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// No `script=`: the file is only brought forward.
    Front,
    /// The script (its stored name) ran.
    Ran(String),
    /// An alert (OK), nothing ran.
    Alert(String),
    /// Not a local `fmp://` URL.
    Unsupported(UrlError),
}

/// Opens `url` on `host` (§2.3, §2.4).
pub fn open_url(url: &str, host: &mut dyn UrlHost) -> Outcome {
    let u = match parse(url) {
        Ok(u) => u,
        Err(e) => return Outcome::Unsupported(e),
    };
    if !host.is_open(&u.file) {
        return Outcome::Alert(not_found(&u.file));
    }
    let Some(wanted) = u.script else {
        return Outcome::Front;
    };
    // 🔸 privilege before the script lookup: with both missing, which
    // alert comes first was not observed.
    if !host.has_privilege(&u.file, URL_PRIVILEGE) {
        return Outcome::Alert(NO_PRIVILEGE.into());
    }
    let wanted = wanted.to_lowercase();
    let Some(name) = host
        .script_names(&u.file)
        .into_iter()
        .find(|n| n.to_lowercase() == wanted)
    else {
        return Outcome::Alert(NO_SCRIPT.into());
    };
    host.run_script(&u.file, &name, &u.param, &u.locals);
    Outcome::Ran(name)
}

/// The names of `rt`'s scripts (folders and separators left out).
pub fn script_names(rt: &Runtime) -> Vec<String> {
    read_scripts(&rt.file)
        .map(|s| {
            s.into_values()
                .filter(|s| s.kind() == Kind::Script)
                .map(|s| s.name)
                .collect()
        })
        .unwrap_or_default()
}

/// Runs `rt`'s script `script` (without regard to case) with `param` and
/// the `$` locals, as text. `false` when there is no such script.
pub fn run_in(
    rt: &mut Runtime,
    script: &str,
    param: &str,
    locals: &[(String, String)],
    calc: &mut dyn Calc,
) -> Result<bool, RecordError> {
    let wanted = script.to_lowercase();
    let id = read_scripts(&rt.file).ok().and_then(|s| {
        s.into_values()
            .find(|s| s.kind() == Kind::Script && s.name.to_lowercase() == wanted)
            .map(|s| s.id)
    });
    let Some(id) = id else {
        return Ok(false);
    };
    let locals: Vec<_> = locals
        .iter()
        .map(|(n, v)| (n.clone(), Value::Text(v.clone())))
        .collect();
    rt.run_with_locals(id, Value::Text(param.into()), &locals, calc)?;
    Ok(true)
}
