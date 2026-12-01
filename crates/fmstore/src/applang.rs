//! LOC-02 v1.0 §2.4: the texts the APPLICATION language writes into a
//! file, whatever the file's regional format: the default fields' names
//! and comments, the new layout name (*Modèle n°…*) and the standard
//! menus' names (between brackets). The standard menu set keeps its
//! English name in the file ([`crate::xmlcopy::STANDARD_SET_NAME`]).
//!
//! French is the only table; any other application language gets it too
//! (🔸 an English application is expected to write English names, not
//! observable). Names are stored by [`crate::text::encode_text`]: one byte
//! per character for Latin-1 (`é` = `E9` before XOR-5A).
//!
//! Displayed only, never stored (§2.5): function and script step names in
//! dialogs are localised, while *Save a Copy as XML* writes English names.

use crate::fields::{DEFAULT_FIELDS, DataType};

/// `(id, name, type, comment, DA)` of the 5 default fields (SCH-02).
pub type DefaultFields = [(u32, &'static str, DataType, &'static str, &'static str); 5];

/// The texts of one application language.
#[derive(Debug)]
pub struct AppTexts {
    pub default_fields: &'static DefaultFields,
    /// The new layout name before its number (`Modèle n°4`, LAY-01).
    pub layout_prefix: &'static str,
    /// Standard menus 1–24, without brackets (SCH-08).
    pub standard_menus: &'static [&'static str; 24],
}

static FRENCH: AppTexts = AppTexts {
    default_fields: &DEFAULT_FIELDS,
    layout_prefix: "Modèle n°",
    standard_menus: &crate::menus::STANDARD_MENUS,
};

/// The texts of application language `language` (a
/// `Get ( ApplicationLanguage )` name).
// ponytail: French is the only table; match on `language` when a second one exists.
pub fn texts(_language: &str) -> &'static AppTexts {
    &FRENCH
}

/// The texts of the host's application language ([`fmlocale::languages`]).
pub fn current() -> &'static AppTexts {
    texts(&fmlocale::languages().application)
}

impl AppTexts {
    /// The name of new layout number `n` (`Modèle n°4`).
    pub fn layout_name(&self, n: u32) -> String {
        format!("{}{n}", self.layout_prefix)
    }
}
