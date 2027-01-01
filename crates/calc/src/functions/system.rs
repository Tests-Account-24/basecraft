//! `Get()` flags about the application and the computer: version,
//! languages, OS version, host name, folders. Paths are in FileMaker's
//! format (`/C:/Users/me/Desktop/`, `/Macintosh HD/Users/me/Desktop/`);
//! in the browser (wasm32) there is no file system and they are empty.

use crate::value::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use web_time::Instant;

/// `Get ( ApplicationVersion )`: FileMaker's "Pro 26.0.1" format. BaseCraft
/// reports the FileMaker Pro release it is checked against (the oracle's
/// 26.0.1), so that solutions testing the version ("≥ 19") keep working.
pub const APPLICATION_VERSION: &str = "Pro 26.0.1";

thread_local! {
    static APP_LANGUAGE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("English") };
}

/// `Get ( ApplicationLanguage )`: the interface language, in English
/// ("English", "French"…), set by the host for its thread.
pub fn set_application_language(language: &'static str) {
    APP_LANGUAGE.with(|l| l.set(language));
}

thread_local! {
    /// Page being previewed or printed and the print job's page count.
    static PAGE: std::cell::Cell<(usize, Option<usize>)> = const { std::cell::Cell::new((0, None)) };
}

/// `Get ( PageNumber )` and `Get ( PageCount )` while the host previews
/// (`count`: `None`) or prints / saves as PDF page `number` (1-based) of
/// `count`; `(0, None)` when done. Claris: PageNumber is 0 when nothing is
/// printed or previewed; PageCount is the page count "in the current print
/// job while it's printing", nothing otherwise.
pub fn set_page(number: usize, count: Option<usize>) {
    PAGE.with(|p| p.set((number, count)));
}

thread_local! {
    /// The open file's encryption at rest: its shared id when encrypted.
    static ENCRYPTION: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// `Get ( EncryptionState )` of the file the host shows: `Some(shared id)`
/// when it was opened with encryption at rest, `None` when plain.
pub fn set_encryption_state(shared_id: Option<String>) {
    ENCRYPTION.with(|e| *e.borrow_mut() = shared_id);
}

thread_local! {
    /// The Use System Formats state (LOC-01 §2.2): 1, the system's formats,
    /// unless a script or the host turned it off.
    static USE_SYSTEM_FORMATS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The script step `Set Use System Formats` (LOC-01 §2.3).
// ponytail: one state per thread, not per open file; BaseCraft shows one
// file at a time.
pub fn set_use_system_formats(on: bool) {
    USE_SYSTEM_FORMATS.with(|s| s.set(on));
}

/// The Use System Formats state.
pub fn use_system_formats() -> fmlocale::UseSystemFormats {
    fmlocale::UseSystemFormats(USE_SYSTEM_FORMATS.with(|s| s.get()))
}

/// Reads the computer's regional formats, once at startup (LOC-01 §2.9),
/// as [`fmlocale::system_locale`] and those of the files made here (§2.1).
/// When they are not known, each file opened gives its own
/// ([`follow_file_locale`]) and a new one has [`fmlocale::iso`]'s.
pub fn read_system_locale() {
    fmlocale::set_computer_locale(computer_formats().map(|l| &*Box::leak(Box::new(l))));
}

/// The computer's regional formats: Windows' settings of the user;
/// elsewhere the usual ones of its region ([`fmlocale::from_tag`]).
pub fn computer_formats() -> Option<fmlocale::LocaleElements> {
    if cfg!(windows) {
        fmlocale::from_windows(&windows_settings(windows_formats()?)?)
    } else if cfg!(target_os = "macos") {
        // ponytail: the first preferred language with the region, not the
        // formats set by hand in System Settings.
        fmlocale::from_tag(&os_locale()?)
    } else {
        posix_formats(env)
    }
}

/// The region whose formats the computer has, `US`, for its usual paper;
/// `None` when it is not known, as in the browser.
pub fn computer_region() -> Option<String> {
    let locale = if cfg!(windows) {
        // Not `os_locale`, the language Windows itself is in.
        windows_setting(windows_formats()?, "LocaleName")
    } else if cfg!(target_os = "macos") {
        os_locale()
    } else {
        posix_locale(env, "LC_PAPER")
    };
    region(&locale?)
}

/// The region of a locale: `US` of `en-US`, `RS` of `sr_Latn_RS.UTF-8`.
fn region(tag: &str) -> Option<String> {
    let mut parts = tag.split(['.', '@']).next()?.split(['-', '_']).skip(1);
    parts.find(|p| p.len() == 2).map(str::to_ascii_uppercase)
}

/// The user's regional settings in Windows, as `reg` prints them.
fn windows_formats() -> Option<&'static str> {
    static OUT: OnceLock<Option<String>> = OnceLock::new();
    // A busy computer can take more than `COMMAND_LIMIT` to start `reg`, and
    // a file made meanwhile would keep other formats than the user's.
    let limit = Duration::from_secs(30);
    let args = ["query", r"HKCU\Control Panel\International"];
    let read = || command_within("reg", &args, limit);
    OUT.get_or_init(read).as_deref()
}

/// The locale the variables give for what `name`, `LC_PAPER`, is for.
fn posix_locale(var: impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    ["LC_ALL", name, "LANG"].iter().find_map(|v| var(v))
}

/// The formats the locale variables name: `LC_TIME`'s, numbers as
/// `LC_NUMERIC` (often another region's than `LANG`).
fn posix_formats(var: impl Fn(&str) -> Option<String>) -> Option<fmlocale::LocaleElements> {
    let of = |name: &str| fmlocale::from_tag(&posix_locale(&var, name)?);
    let numbers = of("LC_NUMERIC")?;
    Some(fmlocale::LocaleElements {
        decimal_sep: numbers.decimal_sep,
        thousands_sep: numbers.thousands_sep,
        list_sep: numbers.list_sep,
        ..of("LC_TIME")?
    })
}

/// On opening a file of locale `file`: the system's when the computer's
/// formats are not known, most files being used where they were made. Not
/// en-US: a computer set to it is known; [`fmlocale::iso`] then.
// ponytail: one for the process, the last file opened's.
pub fn follow_file_locale(file: &'static fmlocale::LocaleElements) {
    if fmlocale::computer_locale().is_none() {
        let us = file.date_order == fmlocale::DateOrder::Mdy;
        fmlocale::set_system_locale(if us { fmlocale::iso() } else { file });
    }
}

/// The settings of LOC-01 §2.9 in `reg query`'s output (`    sShortDate
/// REG_SZ    dd.MM.yyyy`). `reg` writes them in the console's code page:
/// one that is not ASCII is the language's. A language LOC-01 does not
/// describe has English names, as a file of it ([`crate::value::preset`]).
fn windows_settings(out: &str) -> Option<fmlocale::WindowsSettings> {
    let raw = |name: &str| windows_setting(out, name);
    let name = raw("LocaleName")?;
    let lang = fmlocale::language_data(name.split('-').next()?).unwrap_or(fmlocale::en_us());
    // Its region's usual symbols, for what the console loses (`£`).
    let usual = fmlocale::from_tag(&name).unwrap_or_else(|| lang.clone());
    let get = |name: &str, default: &str| {
        raw(name)
            .filter(|v| v.is_ascii() && !v.contains('?'))
            .unwrap_or_else(|| default.to_string())
    };
    let decimal = get("sDecimal", &lang.decimal_sep.to_string());
    // A no-break space or `’` is lost: the language's separator may then be
    // this computer's decimal one (sv-SE, de-CH).
    let thousand = match get("sThousand", &usual.thousands_sep) {
        t if t == decimal => "\u{A0}".to_string(),
        t => t,
    };
    Some(fmlocale::WindowsSettings {
        short_date: raw("sShortDate")?,
        time_format: raw("sTimeFormat")?,
        am_symbol: get("s1159", lang.am.trim_start()),
        pm_symbol: get("s2359", lang.pm.trim_start()),
        decimal,
        thousand,
        list: get("sList", &lang.list_sep.to_string()),
        currency: get("sCurrency", &usual.currency_symbol),
        currency_leading: raw("iCurrency")
            .map_or(lang.currency_leading, |v| matches!(v.as_str(), "0" | "2")),
        measure: u32::from(raw("iMeasure").map_or(!lang.metric, |v| v != "0")),
        locale_name: lang.iso_lang_code.clone(),
    })
}

/// One of the settings in `reg query`'s output.
fn windows_setting(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let v = l.trim_start().strip_prefix(name)?.trim_start();
        let v = v.strip_prefix("REG_SZ")?;
        Some(v.strip_prefix("    ").unwrap_or("").to_string())
    })
}

/// File openings of this instance (CAL-31 v1.2, F11): `_1` exists from
/// the launch, so the first file opened takes 2.
static OPENINGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The number of a file opening (CAL-31 v1.2, F11): 2 for the first file
/// opened, then 3, 4…; never reused after a file closes. The host takes
/// one per opening and keeps it for the file (a second window keeps it).
pub fn next_cache_number() -> u32 {
    OPENINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

thread_local! {
    /// The cache number of the file the host shows ([`set_cache_number`]).
    static CACHE_NUMBER: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

/// `Get ( CacheFileName )`'s `_<n>`: the shown file's opening number
/// ([`next_cache_number`]), set by the host for its thread.
pub fn set_cache_number(n: u32) {
    CACHE_NUMBER.with(|c| c.set(n));
}

pub(super) fn system_get(flag: &str) -> Option<Value> {
    let path = |p: Option<PathBuf>| Value::text(p.map(|p| fm_folder(&p)).unwrap_or_default());
    Some(match flag {
        "ApplicationVersion" => Value::text(APPLICATION_VERSION),
        "UseSystemFormatsState" => Value::int(i64::from(use_system_formats().state())),
        "ApplicationLanguage" => Value::text(APP_LANGUAGE.with(|l| l.get())),
        "SystemLanguage" => Value::text(system_language()),
        "SystemVersion" => Value::text(system_version()),
        "HostName" => Value::text(host_name()),
        // CAL-31 §2.1: text (`2` on Windows). 🔸 The other platforms' values.
        "Device" => Value::text(match std::env::consts::OS {
            "macos" => "1",
            "windows" => "2",
            "ios" => "3",
            "android" => "5",
            "linux" => "6",
            _ => "0",
        }),
        // Claris: "0 if the database is not encrypted", "1 and the shared
        // ID as a return delimited list if the database is encrypted".
        "EncryptionState" => ENCRYPTION.with(|e| match &*e.borrow() {
            Some(id) => Value::text(format!("1\r{id}")),
            None => Value::int(0),
        }),
        // CAL-38 §2.2: every address; cal01 keeps the IPv4 ones.
        "SystemIPAddress" => Value::text(ip_addresses()),
        "DesktopPath" => path(home().map(|h| h.join("Desktop"))),
        "DocumentsPath" => path(home().map(|h| h.join("Documents"))),
        "PreferencesPath" => path(preferences()),
        "TemporaryPath" => path(process_folder()),
        "FileMakerPath" => path(
            std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(Path::to_path_buf)),
        ),
        "SystemDrive" => Value::text(system_drive()),
        // CAL-31 v1.1: the user's temporary folder, and a file name made
        // of the process ID and (v1.2, F11) the file's opening number.
        "CacheFilePath" => path(temporary()),
        "CacheFileName" if cfg!(target_arch = "wasm32") => Value::empty(),
        "CacheFileName" => Value::text(format!(
            "FMTEMPFM{}_{}.tmp",
            std::process::id(),
            CACHE_NUMBER.with(|n| n.get())
        )),
        // Without a file (a script gives the file's drive): the system's.
        "SystemStorageAvailable" => storage_available(""),
        "PageNumber" => Value::int(PAGE.with(|p| p.get().0) as i64),
        "PageCount" => PAGE
            .with(|p| p.get().1)
            .map_or_else(Value::empty, |n| Value::int(n as i64)),
        _ => return None,
    })
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn home() -> Option<PathBuf> {
    env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn preferences() -> Option<PathBuf> {
    if cfg!(windows) {
        env("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Preferences"))
    } else {
        env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".config")))
    }
}

fn temporary() -> Option<PathBuf> {
    // std::env::temp_dir panics where there is no file system.
    if cfg!(target_arch = "wasm32") {
        None
    } else {
        Some(std::env::temp_dir())
    }
}

/// This process's own folder, once made.
static PROCESS_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `Get ( TemporaryPath )` (CAL-31): a folder `S<n>` of the user's temporary
/// folder, made for this process; the temporary folder itself when it cannot
/// be. [`remove_temporary_folder`] deletes it.
fn process_folder() -> Option<PathBuf> {
    let base = temporary()?;
    let mut own = PROCESS_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = own.as_ref().filter(|p| p.is_dir()) {
        return Some(p.clone());
    }
    for n in 1..10_000 {
        let p = base.join(format!("S{n}"));
        match std::fs::create_dir(&p) {
            Ok(()) => {
                *own = Some(p.clone());
                return Some(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    Some(base)
}

/// Deletes the folder `Get ( TemporaryPath )` made, with its files: for the
/// application to call when it quits.
pub fn remove_temporary_folder() {
    let mut own = PROCESS_FOLDER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = own.take() {
        let _ = std::fs::remove_dir_all(p);
    }
}

/// `Get ( HighContrastState )` (CAL-37): Windows' High Contrast setting;
/// false on other systems.
pub fn high_contrast() -> bool {
    static FLAGS: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let key = r"HKCU\Control Panel\Accessibility\HighContrast";
    cfg!(windows)
        && high_contrast_on(&kept(&FLAGS, || {
            command("reg", &["query", key, "/v", "Flags"])
        }))
}

/// `reg query … /v Flags`: "Flags    REG_SZ    127", odd when it is on.
fn high_contrast_on(out: &str) -> bool {
    out.lines()
        .find(|l| l.contains("Flags"))
        .and_then(|l| l.split_whitespace().last()?.parse::<u32>().ok())
        .is_some_and(|f| f & 1 == 1)
}

/// A folder in FileMaker's format, with a trailing slash.
pub fn fm_folder(p: &Path) -> String {
    let mut s = fm_path(p);
    if !s.ends_with('/') {
        s.push('/');
    }
    s
}

/// An absolute path in FileMaker's format, without prefix: `/C:/dir/x`
/// on Windows, `/Volume/dir/x` on macOS (the boot volume's name first),
/// the path itself elsewhere.
pub fn fm_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string();
    if cfg!(windows) {
        match s.strip_prefix("//") {
            // A UNC path: `//server/share/x`.
            Some(_) => s,
            None => format!("/{s}"),
        }
    } else if cfg!(target_os = "macos") && !s.starts_with("/Volumes/") {
        format!("/{}{s}", boot_volume())
    } else if let Some(v) = s.strip_prefix("/Volumes") {
        v.to_string()
    } else {
        s
    }
}

/// The name of the volume mounted at `/` (macOS: the `/Volumes` entry
/// that links to the root).
fn boot_volume() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::fs::read_dir("/Volumes")
            .into_iter()
            .flatten()
            .flatten()
            .find(|e| std::fs::read_link(e.path()).is_ok_and(|t| t == Path::new("/")))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .unwrap_or_else(|| "Macintosh HD".into())
    })
}

fn system_drive() -> String {
    if cfg!(target_arch = "wasm32") {
        String::new()
    } else if cfg!(windows) {
        format!("/{}/", env("SystemDrive").unwrap_or_else(|| "C:".into()))
    } else if cfg!(target_os = "macos") {
        format!("/{}/", boot_volume())
    } else {
        "/".into()
    }
}

/// `Get ( SystemStorageAvailable )` in the browser: empty.
#[cfg(target_arch = "wasm32")]
pub fn storage_available(_file_path: &str) -> Value {
    Value::empty()
}

/// `Get ( SystemStorageAvailable )` (CAL-31 v1.1): the free bytes of the
/// drive holding the file `file_path` (FileMaker form, `file:/C:/d/x.fmp12`),
/// the system drive when empty or unknown; empty when it cannot be read.
#[cfg(not(target_arch = "wasm32"))]
pub fn storage_available(file_path: &str) -> Value {
    let path = file_path.strip_prefix("file:").unwrap_or(file_path);
    // `/C:/…` → `C:/…` (a UNC `//server/…` keeps its slashes).
    let path = match path.as_bytes() {
        [b'/', d, b':', ..] if cfg!(windows) && d.is_ascii_alphabetic() => &path[1..],
        _ => path,
    };
    // macOS paths start with the volume name, not a real folder: the root.
    let dir = Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
        .map_or_else(
            || {
                if cfg!(windows) {
                    PathBuf::from(format!(
                        "{}\\",
                        env("SystemDrive").unwrap_or_else(|| "C:".into())
                    ))
                } else {
                    PathBuf::from("/")
                }
            },
            Path::to_path_buf,
        );
    fs4::available_space(dir).map_or_else(|_| Value::empty(), |n| Value::int(n as i64))
}

/// How long a [`command`] may take: starting waits for one.
const COMMAND_LIMIT: Duration = Duration::from_secs(5);

/// Output of a command, run once per process; `None` when it does not end
/// within [`COMMAND_LIMIT`].
fn command(program: &str, args: &[&str]) -> Option<String> {
    command_within(program, args, COMMAND_LIMIT)
}

fn command_within(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let mut run = std::process::Command::new(program);
    run.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // The app has no console on Windows: `reg` would open one.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0000); // CREATE_NO_WINDOW
    let mut child = run.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        let _ = done.send(out);
    });
    let out = wait.recv_timeout(limit);
    if out.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    Some(String::from_utf8_lossy(&out.ok()?).trim().to_string()).filter(|s| !s.is_empty())
}

/// `Get ( SystemNICAddress )` (CAL-37 §2.2): the hardware address of each
/// network interface, one lowercase `hh:hh:hh:hh:hh:hh` line each, kept
/// [`KEPT`] (Windows `getmac`, Linux `/sys/class/net`, macOS `ifconfig`).
/// Empty when none is known (and in the browser).
pub fn nic_addresses() -> String {
    static NICS: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    kept(&NICS, || {
        let text = if cfg!(windows) {
            command("getmac", &["/fo", "csv", "/nh"])?
        } else if cfg!(target_os = "macos") {
            command("ifconfig", &[])?
        } else {
            std::fs::read_dir("/sys/class/net")
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| std::fs::read_to_string(e.path().join("address")).ok())
                .collect::<Vec<_>>()
                .join("\n")
        };
        Some(mac_lines(&text))
    })
}

/// The machine's IPv4 addresses for `Get ( SystemIPAddress )` (CAL-38
/// §2.2), one per line in the system's adapter order, kept [`KEPT`]
/// (Windows `ipconfig`, macOS `ifconfig`, Linux `hostname -I`); cal01 drops the
/// loopback. Empty when none is known (and in the browser).
pub fn ip_addresses() -> String {
    static IPS: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    kept(&IPS, || {
        let (out, marker) = if cfg!(windows) {
            (command("ipconfig", &[]), "IPv4")
        } else if cfg!(target_os = "macos") {
            (command("ifconfig", &[]), "inet ")
        } else {
            (command("hostname", &["-I"]), "")
        };
        Some(ipv4_lines(&out?, marker))
    })
}

/// How long the network addresses are kept: a script may read them in a
/// loop, and the computer may change network.
const KEPT: Duration = Duration::from_secs(5);

/// What `read` gave less than [`KEPT`] ago, else what it gives now; empty when
/// it fails (kept as well: a command that hangs is not run at every record).
fn kept(cache: &Mutex<Option<(Instant, String)>>, read: impl FnOnce() -> Option<String>) -> String {
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = &*c
        && at.elapsed() < KEPT
    {
        return v.clone();
    }
    let v = read().unwrap_or_default();
    *c = Some((Instant::now(), v.clone()));
    v
}

/// The IPv4 addresses of the lines of `text` that contain `marker`: the
/// first of each line (`IPv4 Address. . : 192.0.2.7`, `inet 192.0.2.7
/// netmask … broadcast …`), or every one with no marker.
fn ipv4_lines(text: &str, marker: &str) -> String {
    let ip = |w: &&str| w.parse::<std::net::Ipv4Addr>().is_ok();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| l.contains(marker)) {
        let mut words = line.split_whitespace().filter(ip);
        if marker.is_empty() {
            out.extend(words);
        } else {
            out.extend(words.next());
        }
    }
    out.join("\n")
}

/// The `hh?hh?hh?hh?hh?hh` words of `text` (`-` or `:` between the pairs),
/// lowercase with `:`, one per line, all-zero ones and repeats left out.
fn mac_lines(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || c == '"' || c == ',') {
        let parts: Vec<&str> = w.split(['-', ':']).collect();
        let hex = |p: &&str| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit());
        if parts.len() != 6 || !parts.iter().all(hex) || parts.iter().all(|p| *p == "00") {
            continue;
        }
        let mac = parts.join(":").to_lowercase();
        if !out.contains(&mac) {
            out.push(mac);
        }
    }
    out.join("\r")
}

/// The machine's SMBIOS system UUID (CAL-30 v1.1 §2.5, for
/// `Get ( PersistentID )`), read once: Windows' computer system product
/// UUID, Linux's `/sys/class/dmi/id/product_uuid` (may need root), macOS's
/// `IOPlatformUUID`. Empty when unknown (and in the browser). Never logged.
pub(super) fn system_uuid() -> &'static str {
    static UUID: OnceLock<String> = OnceLock::new();
    UUID.get_or_init(|| {
        if cfg!(windows) {
            let cmd = "(Get-CimInstance Win32_ComputerSystemProduct).UUID";
            command(
                "powershell",
                &["-NoProfile", "-NonInteractive", "-Command", cmd],
            )
        } else if cfg!(target_os = "macos") {
            command("ioreg", &["-rd1", "-c", "IOPlatformExpertDevice"]).and_then(|o| {
                let l = o.lines().find(|l| l.contains("IOPlatformUUID"))?;
                Some(l.rsplit('"').nth(1)?.to_string())
            })
        } else {
            std::fs::read_to_string("/sys/class/dmi/id/product_uuid").ok()
        }
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
    })
}

/// The computer's name (FileMaker: "the current registered computer name"
/// for a file it hosts, as a local file is).
fn host_name() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        env("COMPUTERNAME")
            .or_else(|| {
                cfg!(target_os = "macos")
                    .then(|| command("scutil", &["--get", "ComputerName"]))
                    .flatten()
            })
            .or_else(|| env("HOSTNAME"))
            .or_else(|| {
                std::fs::read_to_string("/etc/hostname")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| command("hostname", &[]))
            .unwrap_or_default()
    })
    .clone()
}

/// FileMaker's `Get ( SystemVersion )`: "10.0" for Windows 10 and Windows
/// 11, whose version is still 10.0 (CAL-31), the macOS version ("26.0"); the
/// kernel release on Linux.
fn system_version() -> String {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| {
        if cfg!(windows) {
            // `ver`: "Microsoft Windows [Version 10.0.26100.1234]".
            let v = command("cmd", &["/C", "ver"]).unwrap_or_default();
            let digits: String = v
                .rsplit(' ')
                .next()
                .unwrap_or("")
                .trim_end_matches(']')
                .to_string();
            let mut parts = digits.split('.');
            let major = parts.next().unwrap_or("");
            let minor = parts.next().unwrap_or("0");
            match major {
                "" => String::new(),
                m => format!("{m}.{minor}"),
            }
        } else if cfg!(target_os = "macos") {
            let v = command("sw_vers", &["-productVersion"]).unwrap_or_default();
            let mut p = v.split('.');
            match (p.next(), p.next()) {
                (Some(a), b) if !a.is_empty() => format!("{a}.{}", b.unwrap_or("0")),
                _ => String::new(),
            }
        } else {
            std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        }
    })
    .clone()
}

/// The system's language, in English: the locale variables (`LC_ALL`,
/// `LANG`, `LANGUAGE`) first, then the OS's preferred language (Windows'
/// user locale, macOS's preferred languages, through `sys-locale`);
/// English when neither is known (and in the browser).
fn system_language() -> &'static str {
    let code = ["LC_ALL", "LANG", "LANGUAGE"]
        .iter()
        .find_map(|v| env(v))
        .or_else(os_locale)
        .unwrap_or_default()
        .to_lowercase();
    language_name(&code)
}

#[cfg(not(target_arch = "wasm32"))]
fn os_locale() -> Option<String> {
    sys_locale::get_locale()
}

#[cfg(target_arch = "wasm32")]
fn os_locale() -> Option<String> {
    None
}

/// Seconds to add to UTC for the computer's local time now (FileMaker's
/// clock is local). Native: Windows' `ActiveTimeBias` (daylight saving
/// included) or `date +%z`, read again after a minute so that a change of
/// daylight saving time is seen; browser: JavaScript's `Date`. 0 if unknown.
#[cfg(not(target_arch = "wasm32"))]
pub fn utc_offset_secs() -> i64 {
    static CACHE: Mutex<Option<(Instant, i64)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, off)) = *c
        && at.elapsed() < Duration::from_secs(60)
    {
        return off;
    }
    let off = if cfg!(windows) {
        command(
            "reg",
            &[
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation",
                "/v",
                "ActiveTimeBias",
            ],
        )
        .and_then(|o| parse_bias(&o))
    } else {
        command("date", &["+%z"]).and_then(|o| parse_z(&o))
    }
    .unwrap_or(0);
    *c = Some((Instant::now(), off));
    off
}

#[cfg(target_arch = "wasm32")]
pub fn utc_offset_secs() -> i64 {
    // getTimezoneOffset: minutes from local time to UTC.
    -(js_sys::Date::new_0().get_timezone_offset() * 60.0) as i64
}

/// `reg query … /v ActiveTimeBias`: "ActiveTimeBias    REG_DWORD
/// 0xffffffc4", minutes from local time to UTC (−60 for UTC+1).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn parse_bias(out: &str) -> Option<i64> {
    let line = out.lines().find(|l| l.contains("ActiveTimeBias"))?;
    let hex = line.split_whitespace().last()?.strip_prefix("0x")?;
    let bias = u32::from_str_radix(hex, 16).ok()? as i32;
    Some(-(bias as i64) * 60)
}

/// `date +%z`: "+0100", "-0530".
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn parse_z(out: &str) -> Option<i64> {
    let (sign, d) = match out.trim().split_at_checked(1)? {
        ("+", d) => (1, d),
        ("-", d) => (-1, d),
        _ => return None,
    };
    if d.len() != 4 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i64, i64) = (d[..2].parse().ok()?, d[2..].parse().ok()?);
    Some(sign * (h * 3600 + m * 60))
}

/// English name of the language of a locale code ("fr-FR", "de_DE.UTF-8").
fn language_name(code: &str) -> &'static str {
    let lang = code.get(..2).unwrap_or("");
    match lang {
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "es" => "Spanish",
        "nl" => "Dutch",
        "sv" => "Swedish",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "pt" => "Portuguese",
        "da" => "Danish",
        "fi" => "Finnish",
        "nb" | "no" => "Norwegian",
        "pl" => "Polish",
        "ru" => "Russian",
        "cs" => "Czech",
        "tr" => "Turkish",
        "el" => "Greek",
        "hu" => "Hungarian",
        _ => "English",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command that does not end holds nothing back.
    #[test]
    fn a_command_is_not_waited_for_without_end() {
        let start = std::time::Instant::now();
        let (slow, args): (_, &[&str]) = match cfg!(windows) {
            true => ("ping", &["-n", "30", "127.0.0.1"]),
            false => ("sleep", &["30"]),
        };
        assert_eq!(command_within(slow, args, Duration::from_millis(200)), None);
        assert!(start.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn mac_lines() {
        let getmac = r#""00-15-5D-0A-1B-2C","\Device\Tcpip_{X}"
"N/A","Disconnected""#;
        assert_eq!(super::mac_lines(getmac), "00:15:5d:0a:1b:2c");
        let ifconfig = "en0: flags\n\tether a4:83:E7:01:02:03\n\tether a4:83:e7:01:02:03\nlo 00:00:00:00:00:00";
        assert_eq!(super::mac_lines(ifconfig), "a4:83:e7:01:02:03");
    }

    #[test]
    fn ipv4_lines() {
        let ipconfig = "Carte Ethernet :\r\n   Adresse IPv6 de liaison locale. : fe80::1%4\r\n   Adresse IPv4. . . . . . . . . . . . . .: 192.0.2.7\r\n   Masque de sous-réseau. . . : 255.255.255.0\r\n   Passerelle par défaut. . . : 192.0.2.1\r\n   IPv4 Address. . . . . : 198.51.100.3\r\n";
        assert_eq!(
            super::ipv4_lines(ipconfig, "IPv4"),
            "192.0.2.7\n198.51.100.3"
        );
        let ifconfig = "lo0: flags\n\tinet 127.0.0.1 netmask 0xff000000\nen0: flags\n\tinet6 fe80::1\n\tinet 192.0.2.9 netmask 0xffffff00 broadcast 192.0.2.255\n";
        assert_eq!(super::ipv4_lines(ifconfig, "inet "), "127.0.0.1\n192.0.2.9");
        assert_eq!(
            super::ipv4_lines("192.0.2.4 10.0.0.2 fe80::1 \n", ""),
            "192.0.2.4\n10.0.0.2"
        );
    }

    #[test]
    fn fm_paths() {
        if cfg!(windows) {
            assert_eq!(
                fm_folder(Path::new(r"C:\Users\me\Desktop")),
                "/C:/Users/me/Desktop/"
            );
            assert_eq!(
                fm_path(Path::new(r"\\srv\share\x.fmp12")),
                "//srv/share/x.fmp12"
            );
        } else if !cfg!(target_os = "macos") {
            assert_eq!(
                fm_folder(Path::new("/home/me/Desktop")),
                "/home/me/Desktop/"
            );
        }
    }

    /// LOC-01 §2.9's four locales as `reg query` prints them, with a
    /// setting changed by the user and characters lost in the console's
    /// code page.
    #[test]
    fn windows_regional_settings() {
        let of = |name: &str, date: &str, time: &str, rest: &str| {
            let out = format!(
                "\r\nHKEY_CURRENT_USER\\Control Panel\\International\r\n    \
                 LocaleName    REG_SZ    {name}\r\n    sShortDate    REG_SZ    {date}\r\n    \
                 sTimeFormat    REG_SZ    {time}\r\n{rest}"
            );
            fmlocale::from_windows(&windows_settings(&out)?)
        };
        assert_eq!(
            of("de-DE", "dd.MM.yyyy", "HH:mm:ss", "    s1159    REG_SZ    \r\n    sThousand    REG_SZ    .\r\n    iMeasure    REG_SZ    0").as_ref(),
            Some(fmlocale::de_de())
        );
        assert_eq!(
            of(
                "fr-FR",
                "dd/MM/yyyy",
                "HH:mm:ss",
                "    sThousand    REG_SZ    ?\r\n    sCurrency    REG_SZ    \u{FFFD}"
            )
            .as_ref(),
            Some(fmlocale::fr_fr())
        );
        assert_eq!(
            of(
                "en-US",
                "M/d/yyyy",
                "h:mm:ss tt",
                "    iCurrency    REG_SZ    0"
            )
            .as_ref(),
            Some(fmlocale::en_us())
        );
        let gb = of("en-GB", "dd/MM/yyyy", "HH:mm:ss", "").unwrap();
        assert_eq!(
            (gb.date_order, gb.pad_day, gb.twelve_hour),
            (fmlocale::DateOrder::Dmy, true, false)
        );
        let pl = of(
            "pl-PL",
            "dd.MM.yyyy",
            "HH:mm:ss",
            "    sDecimal    REG_SZ    ,",
        )
        .unwrap();
        assert_eq!(
            (pl.date_order, pl.date_sep, pl.decimal_sep),
            (fmlocale::DateOrder::Dmy, '.', ',')
        );
        // What a user can set by hand, and what the console loses: the
        // forms always read back.
        use fmlocale::DateOrder::{Dmy, Ymd};
        let odd = |date: &str, time: &str, rest: &str| of("en-GB", date, time, rest).unwrap();
        for (date, order) in [
            ("ddd dd/MM/yyyy", Dmy),
            ("d MMM yyyy", Dmy),
            ("d' de 'MMMM' de 'yyyy", Dmy),
            ("ddMMyyyy", Dmy),
            ("yyyy\u{FFFD}NM\u{FFFD}\u{FFFD}d\u{FFFD}\u{FFFD}", Ymd),
        ] {
            let e = odd(date, "HH'h'mm", "");
            assert_eq!(
                (e.date_order, e.date_sep, e.time_sep),
                (order, '/', ':'),
                "{date}"
            );
        }
        let none = "    s1159    REG_SZ    \r\n    s2359    REG_SZ    \r\n";
        assert!(!odd("dd/MM/yyyy", "h:mm:ss tt", none).twelve_hour);
        assert!(odd("dd/MM/yyyy", "h:mm:ss tt", "").twelve_hour);
        let sv = "    sDecimal    REG_SZ    ,\r\n    sThousand    REG_SZ    \u{FFFD}";
        let sv = of("sv-SE", "yyyy-MM-dd", "HH:mm:ss", sv).unwrap();
        assert_eq!((sv.decimal_sep, sv.thousands_sep.as_str()), (',', "\u{A0}"));
        // What the console loses of a British and a Swiss computer.
        let lost = "    sCurrency    REG_SZ    \u{FFFD}\r\n    sThousand    REG_SZ    \u{FFFD}";
        let gb = of("en-GB", "dd/MM/yyyy", "HH:mm:ss", lost).unwrap();
        assert_eq!(gb.currency_symbol, "£");
        let ch = of(
            "de-CH",
            "dd.MM.yyyy",
            "HH:mm:ss",
            &format!("    sDecimal    REG_SZ    .\r\n{lost}"),
        );
        let ch = ch.unwrap();
        assert_eq!((ch.decimal_sep, ch.thousands_sep.as_str()), ('.', "’"));
    }

    /// Dates and numbers may follow two regions; one that is not known
    /// leaves the computer's formats unknown.
    #[test]
    fn locale_variables() {
        let of = |vars: &[(&str, &str)]| {
            let get = |n: &str| Some(vars.iter().find(|v| v.0 == n)?.1.to_string());
            posix_formats(get).map(|l| (l.date_order, l.decimal_sep))
        };
        use fmlocale::DateOrder::{Dmy, Mdy};
        assert_eq!(of(&[("LANG", "en_GB.UTF-8")]), Some((Dmy, '.')));
        let mixed = [("LANG", "en_US.UTF-8"), ("LC_NUMERIC", "de_DE.UTF-8")];
        assert_eq!(of(&mixed), Some((Mdy, ',')));
        let all = [mixed[0], mixed[1], ("LC_ALL", "sv_SE")];
        assert_eq!(of(&all), Some((fmlocale::DateOrder::Ymd, ',')));
        assert_eq!(of(&[mixed[0], ("LC_NUMERIC", "C")]), None);
        assert_eq!(of(&[]), None);
    }

    /// The region, for the usual paper: `LC_PAPER` may be another's than
    /// `LANG`; a language alone and `C` have none.
    #[test]
    fn regions() {
        for (tag, want) in [
            ("en-US", Some("US")),
            ("fr_CA.UTF-8", Some("CA")),
            ("sr_Latn_RS", Some("RS")),
            ("ca_ES@valencia", Some("ES")),
            ("es-419", None),
            ("fr", None),
            ("C.UTF-8", None),
        ] {
            assert_eq!(region(tag).as_deref(), want, "{tag}");
        }
        let of = |vars: &[(&str, &str)]| {
            let get = |n: &str| Some(vars.iter().find(|v| v.0 == n)?.1.to_string());
            region(&posix_locale(get, "LC_PAPER")?)
        };
        let paper = [("LANG", "en_US.UTF-8"), ("LC_PAPER", "de_DE.UTF-8")];
        assert_eq!(of(&paper[..1]).as_deref(), Some("US"));
        assert_eq!(of(&paper).as_deref(), Some("DE"));
        let all = [paper[0], paper[1], ("LC_ALL", "es_MX")];
        assert_eq!(of(&all).as_deref(), Some("MX"));
        assert_eq!(of(&[]), None);
        let reg = "\r\nHKEY_CURRENT_USER\\Control Panel\\International\r\n    \
                   Locale    REG_SZ    00000409\r\n    LocaleName    REG_SZ    en-US\r\n";
        assert_eq!(windows_setting(reg, "LocaleName").as_deref(), Some("en-US"));
    }

    #[test]
    fn utc_offsets() {
        let reg = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\…\r\n    ActiveTimeBias    REG_DWORD    0xffffffc4\r\n";
        assert_eq!(parse_bias(reg), Some(3600));
        assert_eq!(parse_bias("ActiveTimeBias REG_DWORD 0x12c"), Some(-18_000));
        assert_eq!(parse_z("+0100\n"), Some(3600));
        assert_eq!(parse_z("-0530"), Some(-19_800));
        assert_eq!(parse_z("UTC"), None);
        // The computer's offset: whole quarter hours within ±14 h.
        let off = utc_offset_secs();
        assert!(off % 900 == 0 && off.abs() <= 14 * 3600, "{off}");
        // Get ( CurrentTimestamp ) is local, the UTC milliseconds are not.
        let get = |f: &str| match super::super::builtin_get(f) {
            Some(Value::Timestamp(n) | Value::Number(n)) => crate::num::to_i64(&n).unwrap(),
            v => panic!("{v:?}"),
        };
        let utc_ms = get("CurrentTimeUTCMilliseconds");
        let local = get("CurrentTimestamp");
        // Both count from 0001-01-01.
        let diff = local - utc_ms / 1000 - off;
        assert!(diff.abs() <= 2, "{diff}");
    }

    #[test]
    fn system_flags() {
        let t = |f: &str| system_get(f).map(|v| v.to_text()).unwrap_or_default();
        assert_eq!(t("ApplicationVersion"), "Pro 26.0.1");
        assert_eq!(t("ApplicationLanguage"), "English");
        set_application_language("French");
        assert_eq!(t("ApplicationLanguage"), "French");
        set_application_language("English");
        assert_eq!(t("EncryptionState"), "0");
        set_encryption_state(Some("31725".into()));
        assert_eq!(t("EncryptionState"), "1\r31725");
        set_encryption_state(None);
        // A local file's constants are cal01's.
        assert_eq!(system_get("UserCount"), None);
        assert!(t("DesktopPath").ends_with("/Desktop/"));
        assert_eq!(language_name("fr-fr"), "French");
        assert_eq!(language_name("de_de.utf-8"), "German");
        assert_eq!(language_name(""), "English");
        if cfg!(windows) {
            assert_eq!(t("Device"), "2");
            assert!(["10.0", "6.3"].contains(&t("SystemVersion").as_str()));
            assert!(t("SystemDrive").ends_with(":/"));
        }
        // CAL-31 v1.1.
        let pid = std::process::id();
        assert_eq!(t("CacheFileName"), format!("FMTEMPFM{pid}_1.tmp"));
        assert_eq!(t("CacheFilePath"), fm_folder(&std::env::temp_dir()));
        let free = system_get("SystemStorageAvailable");
        assert!(
            matches!(&free, Some(v) if v.to_text().parse::<u64>().is_ok_and(|n| n > 0)),
            "{free:?}"
        );
        // A file in the temporary folder, in FilePath's form.
        let file = format!("file:{}", fm_path(&std::env::temp_dir().join("x.fmp12")));
        let free = storage_available(&file).to_text();
        assert!(free.parse::<u64>().is_ok_and(|n| n > 0), "{file}: {free}");
    }

    /// CAL-31 v1.2 F11: `_1` from the launch; each file opening takes the
    /// next number, which the file keeps (a second window too) and which
    /// is not reused after it closes (`hrw` → `_2`, `h2` → `_3`, `h2`
    /// reopened → `_4`).
    #[test]
    fn cache_file_numbers() {
        let pid = std::process::id();
        let name = || system_get("CacheFileName").map(|v| v.to_text());
        if cfg!(target_arch = "wasm32") {
            return;
        }
        assert_eq!(name(), Some(format!("FMTEMPFM{pid}_1.tmp")));
        let hrw = next_cache_number();
        let h2 = next_cache_number();
        let reopened = next_cache_number();
        assert!(hrw >= 2 && h2 == hrw + 1 && reopened == h2 + 1);
        set_cache_number(h2);
        assert_eq!(name(), Some(format!("FMTEMPFM{pid}_{h2}.tmp")));
        set_cache_number(1);
    }

    /// CAL-37, CAL-38: read again after a while, a failure too.
    #[test]
    fn network_addresses_are_read_again() {
        let cache: Mutex<Option<(Instant, String)>> = Mutex::new(None);
        let old = || {
            let mut c = cache.lock().unwrap();
            c.as_mut().unwrap().0 = Instant::now().checked_sub(KEPT).unwrap();
        };
        assert_eq!(kept(&cache, || None), "");
        assert_eq!(kept(&cache, || Some("a".into())), "");
        old();
        assert_eq!(kept(&cache, || Some("a".into())), "a");
        assert_eq!(kept(&cache, || Some("b".into())), "a");
        old();
        assert_eq!(kept(&cache, || Some("b".into())), "b");
    }

    #[test]
    fn high_contrast_flag() {
        let out =
            |f| format!("\r\nHKEY_CURRENT_USER\\Control Panel\r\n    Flags    REG_SZ    {f}\r\n");
        assert!(high_contrast_on(&out(127)));
        assert!(!high_contrast_on(&out(126)));
        assert!(!high_contrast_on(""));
    }

    /// PLG-02 §2.3: this computer's, not the observed one's.
    #[test]
    fn plugins_environment_is_this_computers() {
        let get = |f| crate::functions::builtin_get(f).unwrap().to_text();
        let json = get("InstalledFMPluginsAsJSON");
        for f in ["ApplicationArchitecture", "SystemPlatform", "SystemVersion"] {
            assert!(json.contains(&get(f)), "{json}");
        }
    }
}
