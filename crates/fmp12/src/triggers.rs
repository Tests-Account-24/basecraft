//! Script triggers (`docs/FORMAT.md` §8, "Script triggers"), decoded by
//! setting every trigger in FileMaker 26 on copies of Tasks and diffing.
//!
//! A layout keeps its triggers in `[4].[5].[L].[48]`, an object in
//! `[4].[5].[L].[5].[obj].[48]`: key 4 = u16 number of triggers, then one
//! node `[48].[5].[128 + event]` per trigger. Its key 1 is the record
//!
//! | Bytes | Meaning |
//! |------:|---------|
//! | 0–1 | event id, u16 ([`event`]) |
//! | 2… | script, length-prefixed `01` + path integer |
//! | +1 | `00` (an empty length-prefixed slot; FileMaker 26 writes it, older files do not) |
//! | +4 | modes, u32 ([`mode`]) |
//! | +6 | zeros |
//!
//! and its parameter is a calculation in `[128 + event].[49]` (keys 4, 5, 6).
//!
//! File triggers are references in the file options, key `02 18`
//! ([`file_options`], APP-02 §2.1); they take no parameter (§2.3).

use std::collections::BTreeMap;

use crate::scripts::Calc;
use fmstore::file_options::{self, FileOptions};

use crate::{Error, File};

/// Trigger events by id (XML `ScriptTrigger id`).
pub mod event {
    pub const OBJECT_ENTER: u16 = 1;
    pub const OBJECT_EXIT: u16 = 2;
    pub const OBJECT_MODIFY: u16 = 3;
    pub const OBJECT_SAVE: u16 = 4;
    pub const OBJECT_KEYSTROKE: u16 = 5;
    pub const OBJECT_VALIDATE: u16 = 6;
    /// ponytail: by elimination (the one object event between 6 and 8 that
    /// a field does not offer); not seen.
    pub const PANEL_SWITCH: u16 = 7;
    pub const OBJECT_AVPLAYER_CHANGE: u16 = 8;
    pub const LAYOUT_ENTER: u16 = 101;
    pub const LAYOUT_KEYSTROKE: u16 = 102;
    pub const RECORD_LOAD: u16 = 103;
    pub const RECORD_COMMIT: u16 = 104;
    pub const RECORD_REVERT: u16 = 105;
    pub const MODE_ENTER: u16 = 106;
    pub const MODE_EXIT: u16 = 107;
    pub const LAYOUT_EXIT: u16 = 109;
    pub const VIEW_CHANGE: u16 = 110;
    pub const LAYOUT_SIZE_CHANGE: u16 = 111;
    pub const GESTURE_TAP: u16 = 112;
    pub const EXTERNAL_COMMAND_RECEIVED: u16 = 113;
    pub const FIRST_WINDOW_OPEN: u16 = 201;
    pub const LAST_WINDOW_CLOSE: u16 = 202;
    pub const WINDOW_OPEN: u16 = 204;
    pub const WINDOW_CLOSE: u16 = 205;
    pub const FILE_AVPLAYER_CHANGE: u16 = 206;
    pub const WINDOW_TRANSACTION: u16 = 209;
}

/// FileMaker's name of an event (XML `action`).
pub fn event_name(e: u16) -> Option<&'static str> {
    use event::*;
    Some(match e {
        OBJECT_ENTER => "OnObjectEnter",
        OBJECT_EXIT => "OnObjectExit",
        OBJECT_MODIFY => "OnObjectModify",
        OBJECT_SAVE => "OnObjectSave",
        OBJECT_KEYSTROKE => "OnObjectKeystroke",
        OBJECT_VALIDATE => "OnObjectValidate",
        PANEL_SWITCH => "OnPanelSwitch",
        OBJECT_AVPLAYER_CHANGE => "OnObjectAVPlayerChange",
        LAYOUT_ENTER => "OnLayoutEnter",
        LAYOUT_KEYSTROKE => "OnLayoutKeystroke",
        RECORD_LOAD => "OnRecordLoad",
        RECORD_COMMIT => "OnRecordCommit",
        RECORD_REVERT => "OnRecordRevert",
        MODE_ENTER => "OnModeEnter",
        MODE_EXIT => "OnModeExit",
        LAYOUT_EXIT => "OnLayoutExit",
        VIEW_CHANGE => "OnViewChange",
        LAYOUT_SIZE_CHANGE => "OnLayoutSizeChange",
        GESTURE_TAP => "OnGestureTap",
        EXTERNAL_COMMAND_RECEIVED => "OnExternalCommandReceived",
        FIRST_WINDOW_OPEN => "OnFirstWindowOpen",
        LAST_WINDOW_CLOSE => "OnLastWindowClose",
        WINDOW_OPEN => "OnWindowOpen",
        WINDOW_CLOSE => "OnWindowClose",
        FILE_AVPLAYER_CHANGE => "OnFileAVPlayerChange",
        WINDOW_TRANSACTION => "OnWindowTransaction",
        _ => return None,
    })
}

/// Mode bits of a layout or object trigger (all three seen).
pub mod mode {
    pub const BROWSE: u32 = 1;
    pub const FIND: u32 = 2;
    pub const PREVIEW: u32 = 4;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub event: u16,
    /// Script id.
    pub script: u32,
    /// Modes it runs in ([`mode`]); 0 for file triggers.
    pub modes: u32,
    pub parameter: Option<Calc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Triggers {
    /// Layout id → its triggers.
    pub layouts: BTreeMap<u32, Vec<Trigger>>,
    /// (layout id, object id) → its triggers.
    pub objects: BTreeMap<(u32, u64), Vec<Trigger>>,
    /// File triggers (OnFirstWindowOpen…).
    pub file: Vec<Trigger>,
    /// File Options › Open › "Switch to layout": the layout the first
    /// window opens on.
    pub open_layout: Option<u32>,
}

impl Triggers {
    /// Script and parameter of the layout's trigger for `event` in a mode.
    pub fn layout(&self, layout: u32, event: u16, mode_bit: u32) -> Option<&Trigger> {
        self.layouts
            .get(&layout)?
            .iter()
            .find(|t| t.event == event && (t.modes == 0 || t.modes & mode_bit != 0))
    }

    /// The object's trigger for `event` in a mode (SCR-04 §2.1: object
    /// triggers have modes too, browse only by default).
    pub fn object(&self, layout: u32, object: u64, event: u16, mode_bit: u32) -> Option<&Trigger> {
        self.objects
            .get(&(layout, object))?
            .iter()
            .find(|t| t.event == event && t.modes & mode_bit != 0)
    }

    pub fn file(&self, event: u16) -> Option<&Trigger> {
        self.file.iter().find(|t| t.event == event)
    }
}

/// An `fmstore::triggers::Trigger` (SCR-04 §2.5) as the app's.
fn of_store(t: fmstore::triggers::Trigger) -> Trigger {
    Trigger {
        event: t.event,
        script: t.script,
        modes: u32::from(t.modes),
        parameter: t.param.map(|c| Calc(c.source)),
    }
}

/// The layout and object triggers read by `fmstore::triggers` (SCR-04),
/// split as [`Triggers::layouts`] and [`Triggers::objects`].
#[allow(clippy::type_complexity)]
pub fn split(
    all: fmstore::triggers::Triggers,
) -> (
    BTreeMap<u32, Vec<Trigger>>,
    BTreeMap<(u32, u64), Vec<Trigger>>,
) {
    let (mut layouts, mut objects) = (BTreeMap::new(), BTreeMap::new());
    for ((l, o), ts) in all {
        let ts: Vec<Trigger> = ts.into_iter().map(of_store).collect();
        if ts.is_empty() {
            continue;
        }
        match o {
            None => layouts.insert(l, ts),
            Some(o) => objects.insert((l, u64::from(o)), ts),
        };
    }
    (layouts, objects)
}

/// File options (APP-02 §2.1), key `02 18`, read by
/// `fmstore::file_options`. Kept here, outside the clean crate: a value
/// that ends after `00 64 00 01` (older files, the starter templates
/// among them: 32 bytes) is read as if OnWindowTransaction and its field
/// byte were there and empty.
pub fn file_options(bytes: &[u8]) -> Result<Option<FileOptions>, Error> {
    let raw = fmstore::tree::lookup(bytes, &[vec![file_options::NODE]], &[file_options::KEY])?;
    Ok(raw.and_then(|v| decode_options(&v)))
}

/// [`file_options`] on the value itself.
pub fn decode_options(v: &[u8]) -> Option<FileOptions> {
    FileOptions::decode(v).or_else(|| FileOptions::decode(&[v, &[0, 0]].concat()))
}

/// The file triggers of `o`, in the order of the *Déclencheurs de script*
/// tab (APP-02 §2.3). They take no parameter.
pub fn file_triggers(o: &FileOptions) -> Vec<Trigger> {
    use event::*;
    [
        (FIRST_WINDOW_OPEN, o.on_first_window_open),
        (LAST_WINDOW_CLOSE, o.on_last_window_close),
        (WINDOW_OPEN, o.on_window_open),
        (WINDOW_CLOSE, o.on_window_close),
        (FILE_AVPLAYER_CHANGE, o.on_file_av_player_change),
        (WINDOW_TRANSACTION, o.on_window_transaction),
    ]
    .into_iter()
    .filter_map(|(event, s)| {
        Some(Trigger {
            event,
            script: s?,
            modes: 0,
            parameter: None,
        })
    })
    .collect()
}

/// The layout the first window opens on: « Activer le modèle » (bit
/// `0040`, APP-02 §2.2) and its layout reference, kept when the bit is
/// off (A13).
///
/// Kept from before APP-02, outside the clean crate: the switch also
/// needs `02` in the second byte of the 10-byte group (🔸 in the spec).
/// The starter templates have the bit on and name layout 3 with `01`
/// there, yet open on their first layout (Contacts' list sorts itself
/// from its OnLayoutEnter); the one user file seen opening on its layout
/// has `02`.
pub fn open_layout(o: &FileOptions) -> Option<u32> {
    (o.flags.switch_layout && o.fixed2[1] == 2)
        .then_some(o.open_layout)
        .flatten()
}

/// Every trigger of the file: the layouts' and objects' through
/// `fmstore::triggers::read_triggers` (SCR-04), the file's through
/// [`file_options`] (APP-02).
pub fn triggers(file: &File) -> Result<Triggers, Error> {
    let mut out = Triggers::default();
    if let Some(o) = file_options(file.bytes())? {
        out.file = file_triggers(&o);
        out.open_layout = open_layout(&o);
    }
    (out.layouts, out.objects) = split(fmstore::triggers::read_triggers(file.bytes())?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(s: &str) -> FileOptions {
        let s: String = s.split_whitespace().collect();
        let b: Vec<u8> = (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect();
        decode_options(&b).unwrap()
    }

    #[test]
    fn file_trigger_slots() {
        // APP-02 §2.1: the six triggers on scripts 3–8.
        let o = decode(
            "0000 021C 0101 020103 020104 020101 0001000000010000 0200 020105 020106 \
             00000000 020107 00640001 020108 00",
        );
        let got: Vec<(u16, u32)> = file_triggers(&o)
            .iter()
            .map(|t| (t.event, t.script))
            .collect();
        assert_eq!(
            got,
            [(201, 3), (202, 4), (204, 5), (205, 6), (206, 7), (209, 8)]
        );
        // A13: « Activer le modèle » off keeps the reference, no switch.
        assert_eq!((o.open_layout, open_layout(&o)), (Some(1), None));
        // The templates (32 bytes, no OnWindowTransaction): no triggers;
        // bit `0040` and layout 3, but they open on their first layout.
        let tpl = decode("0000044301010000020103000100000001000002000000000000000003e70001");
        assert!(file_triggers(&tpl).is_empty());
        assert_eq!((tpl.open_layout, open_layout(&tpl)), (Some(3), None));
        // A user file: « Activer le modèle » on layout 100.
        let user = decode("0000044304010000020164000200000001000002000000000000000000640001");
        assert!(file_triggers(&user).is_empty());
        assert_eq!(open_layout(&user), Some(100));
    }
}
