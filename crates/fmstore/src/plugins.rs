//! PLG-02 v1.1 (plug-in installation) and PLG-01 v1.0 (the observable
//! envelope of plug-ins): step 157 *Installer le fichier de plug-in*, the
//! unsigned-plug-in prompt, and what `Get ( InstalledFMPlugins )` and
//! `Get ( InstalledFMPluginsAsJSON )` report.
//!
//! **BaseCraft never loads or runs native plug-in code.** There is no DLL
//! loading, no FFI and no `unsafe` here. "Loading" is the abstract
//! [`PluginLoader`]; the default ([`NoLoader`]) always fails, so every
//! installed file ends in error 1550 (« L'initialisation … a échoué. ») and
//! is listed nowhere. The plug-in programming interface itself (entry
//! point, messages, external functions, plug-in steps) is out of scope
//! (🔸 PLG-01 §4): the spec does not give it.
//!
//! Installing (PLG-02 §2.1–2.2):
//! - the setting *Autoriser les solutions à installer des fichiers* off:
//!   error 3, no alert, nothing written;
//! - a name not ending in `.fmx64` (case ignored), or an empty container:
//!   error 1551, nothing written;
//! - otherwise the bytes are written as they are into the host's folder
//!   (with its empty `Saved` subfolder); a file already there under that
//!   name is moved into `Saved\` first;
//! - then loading: a Windows image (`MZ`, 🔸 every one is taken as
//!   unsigned) asks [`UnsignedPrompt`] first, unless error capture is on
//!   (no prompt, 1550). *Annuler*: error 1, the file stays written.

use std::path::{Path, PathBuf};

use crate::containers::{self, Disk};
use crate::runtime::FileSystem;

/// The step's code (SCR-21).
pub use crate::scripts::INSTALL_PLUGIN_FILE;

/// The user cancelled at the unsigned-plug-in prompt (PLG-01 §2.3).
pub const CANCELLED: u16 = 1;
/// The setting forbids solutions to install files (PLG-02 §2.2).
pub const NOT_ALLOWED: u16 = 3;
/// The file was written but did not become a working plug-in.
pub const INIT_FAILED: u16 = 1550;
/// Not a plug-in file: wrong extension or empty container.
pub const NOT_A_PLUGIN: u16 = 1551;

/// The plug-in extension on Windows 64-bit, compared without case.
pub const EXTENSION: &str = "fmx64";

/// The alert after *Annuler* at the unsigned prompt (*Continuer* /
/// *Annuler*).
pub const CANCELLED_TEXT: &str =
    "Installer le fichier de plug-in a été annulé. Continuer l'exécution du script ?";

/// Turns an installed file into a working plug-in. BaseCraft has no
/// implementation that runs native code: the default fails.
pub trait PluginLoader {
    /// `true` when the plug-in at `path` initialised.
    fn init(&mut self, _path: &Path) -> bool {
        false
    }
}

/// The default loader: initialisation always fails (1550).
pub struct NoLoader;

impl PluginLoader for NoLoader {}

/// « "<name>.fmplugin" provient d'un développeur non identifié » (PLG-01
/// §2.2), raised before loading an unsigned image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsignedPrompt {
    /// The title line; the name shown ends in `.fmplugin`, not `.fmx64`.
    pub title: String,
    pub text: &'static str,
    /// *Toujours charger ce plug-in*, unticked (🔸 where it is kept).
    pub always_load: (&'static str, bool),
    /// Left to right.
    pub buttons: [&'static str; 2],
}

impl UnsignedPrompt {
    pub fn new(file_name: &str) -> Self {
        let stem = Path::new(file_name)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        Self {
            title: format!("\"{stem}.fmplugin\" provient d'un développeur non identifié"),
            text: "Ce plug-in n'est pas signé numériquement par son développeur. \
                   FileMaker Pro ne peut pas vérifier s'il a été altéré. \
                   Voulez-vous quand même charger ce plug-in ?",
            always_load: ("Toujours charger ce plug-in", false),
            buttons: ["Charger le plug-in", "Annuler"],
        }
    }
}

/// What the host supplies for plug-ins.
pub struct PluginHost {
    /// *Réglages › Plug-ins › Autoriser les solutions à installer des
    /// fichiers* (default on).
    pub allow_install: bool,
    /// Where plug-ins are installed ([`default_folder`] by default).
    pub folder: Option<PathBuf>,
    pub loader: Box<dyn PluginLoader>,
    /// Answers [`UnsignedPrompt`]: `true` = *Charger le plug-in*. Default
    /// *Annuler* (🔸 the prompt's default button was not observed).
    pub respond: Box<dyn FnMut(&UnsignedPrompt) -> bool>,
}

impl Default for PluginHost {
    fn default() -> Self {
        Self {
            allow_install: true,
            folder: default_folder(),
            loader: Box::new(NoLoader),
            respond: Box::new(|_| false),
        }
    }
}

/// `%LOCALAPPDATA%\FileMaker\FileMaker Pro\26.0\Extensions\` (PLG-02 §2.1).
pub fn default_folder() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("FileMaker")
            .join("FileMaker Pro")
            .join("26.0")
            .join("Extensions"),
    )
}

/// The result of one install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    /// `Get ( LastError )`.
    pub code: u16,
    /// The step's own alert text (shown when error capture is off).
    /// `None` with [`NOT_ALLOWED`] means no alert at all.
    pub alert: Option<String>,
    /// The unsigned prompt, when it was shown.
    pub prompt: Option<UnsignedPrompt>,
    /// Where the file was written.
    pub written: Option<PathBuf>,
}

impl Install {
    fn code(code: u16) -> Self {
        Self {
            code,
            alert: None,
            prompt: None,
            written: None,
        }
    }
}

fn init_failed(name: &str) -> String {
    format!("L'initialisation de \u{201C}{name}\u{201D} a échoué.")
}

/// Step 157 on a container holding `content` (name, bytes; `None` when
/// empty). `capture` is *Gestion erreurs*.
pub fn install(
    host: &mut PluginHost,
    content: Option<(&str, &[u8])>,
    capture: bool,
    fs: &mut dyn FileSystem,
) -> Install {
    if !host.allow_install {
        return Install::code(NOT_ALLOWED);
    }
    let Some((name, bytes)) = content.filter(|(n, _)| {
        Path::new(n)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
    }) else {
        return Install::code(NOT_A_PLUGIN);
    };
    let Some(dir) = host.folder.clone() else {
        return Install::code(INIT_FAILED);
    };
    let saved = dir.join("Saved");
    let path = dir.join(name);
    fs.create_dir_all(&saved);
    if fs.is_file(&path) {
        fs.rename(&path, &saved.join(name));
    }
    if !fs.write(&path, bytes) {
        return Install::code(INIT_FAILED);
    }
    let mut out = Install {
        code: 0,
        alert: None,
        prompt: None,
        written: Some(path.clone()),
    };
    if bytes.starts_with(b"MZ") {
        if capture {
            // PLG-01 A2: no prompt, not loaded.
            out.code = INIT_FAILED;
            return out;
        }
        let p = UnsignedPrompt::new(name);
        let load = (host.respond)(&p);
        out.prompt = Some(p);
        if !load {
            out.code = CANCELLED;
            out.alert = Some(CANCELLED_TEXT.into());
            return out;
        }
    }
    if !host.loader.init(&path) {
        out.code = INIT_FAILED;
        out.alert = Some(init_failed(name));
    }
    out
}

/// A container's name and bytes from its record text, read through `fs`
/// (external and reference files relative to `dir`, the file's folder);
/// `None` when empty or unreadable.
pub fn container(
    file: &[u8],
    table: u32,
    text: &str,
    fs: &dyn FileSystem,
    dir: &Path,
) -> Option<(String, Vec<u8>)> {
    let v = containers::Value::parse(text)?;
    let c = containers::read(file, table, &v, &FsDisk { fs, dir }).ok()?;
    Some((c.name, c.bytes))
}

/// A read-only [`Disk`] over a [`FileSystem`].
struct FsDisk<'a> {
    fs: &'a dyn FileSystem,
    dir: &'a Path,
}

impl Disk for FsDisk<'_> {
    fn read(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.fs
            .read(&self.dir.join(path))
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
    fn write(&mut self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }
    fn remove(&mut self, _: &str) -> std::io::Result<()> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    }
}

/// `Get ( InstalledFMPlugins )`: no plug-in ever initialises, so empty.
pub fn installed_fm_plugins() -> String {
    String::new()
}

/// The machine values of `Get ( InstalledFMPluginsAsJSON )`, from the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    pub architecture: String,
    /// `Get ( SystemPlatform )`.
    pub platform: i32,
    /// The OS's major.minor version.
    pub version: String,
}

impl Default for Environment {
    /// PLG-02 §2.3's values.
    fn default() -> Self {
        Self {
            architecture: "x86_64".into(),
            platform: -2,
            version: "10.0".into(),
        }
    }
}

/// `Get ( InstalledFMPluginsAsJSON )` with no plug-in loaded (PLG-02
/// §2.3), tab-indented, `\r` line breaks. 🔸 The shape of a non-null
/// `plugins` is unknown.
pub fn installed_fm_plugins_as_json(env: &Environment) -> String {
    format!(
        "{{\r\t\"APIVers\" : 2,\r\t\"environment\" : \r\t{{\r\t\t\"architecture\" : \"{}\",\r\t\t\"platform\" : {},\r\t\t\"version\" : \"{}\"\r\t}},\r\t\"plugins\" : null\r}}",
        env.architecture, env.platform, env.version
    )
}
