//! Writing scripts (`docs/FORMAT.md` §8): typed step parameters back to
//! step records and parameter trees, and [`save_scripts`], which rebuilds
//! a file with edited, new and deleted scripts.
//!
//! Untouched scripts keep their bytes. An edited script gets its step list
//! and its parameter nodes `[17].[5].[S].[5]` rebuilt from [`Step::raw`] and
//! [`Step::raw_params`]; [`Step::sync`] writes a step's typed parameters
//! into those two first. Decoding then encoding any template script gives
//! back FileMaker's bytes (tests in `tests/scripts_save.rs`).

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::compiled;
use crate::save::{
    encode_text, entry_kv, fresh_uuid, id_ref, ipath, kv_entry, len_int, marker, path_elem,
    read_id_ref, read_len_int, spelled, value_entries,
};
use crate::scripts::{
    Calc, FieldRef, LayoutDest, RawParams, RecordDest, STEP_LEN, Script, SortOrder, Step,
    StepParams, Target, id, opt, step_number,
};
use crate::write::{self, Entry, Item};
use crate::{Error, File};

impl RawParams {
    /// Removes everything at or under `p`.
    pub fn clear(&mut self, p: &[u32]) {
        self.kv.retain(|(path, _), _| !path.starts_with(p));
        self.long.retain(|(path, _, _)| !path.starts_with(p));
        self.markers.retain(|m| !m.starts_with(p));
    }

    /// Sets `key` at `path`, creating the nodes on the way.
    pub fn put(&mut self, path: &[u32], key: u32, v: Vec<u8>) {
        for i in 0..=path.len() {
            self.markers.insert(path[..i].to_vec());
        }
        self.kv.insert((path.to_vec(), key), v);
    }

    /// [`Self::put`]; over 1000 bytes the value is cut (STO-03b, as every
    /// long value): `path + [key]` holds its length in key 0 and pieces of
    /// 1000 bytes in keys 1…. [`Self::get`] joins them.
    fn put_cut(&mut self, path: &[u32], key: u32, v: Vec<u8>) {
        if v.len() <= 1000 {
            return self.put(path, key, v);
        }
        let mut sub = path.to_vec();
        sub.push(key);
        self.put(&sub, 0, (v.len() as u32).to_be_bytes().to_vec());
        for (i, c) in v.chunks(1000).enumerate() {
            self.put(&sub, i as u32 + 1, c.to_vec());
        }
    }

    /// Drops node `p` when nothing is left in it.
    fn prune(&mut self, p: &[u32]) {
        let used = self.kv.keys().any(|(x, _)| x.starts_with(p))
            || self.long.iter().any(|(x, ..)| x.starts_with(p))
            || self
                .markers
                .iter()
                .any(|m| m.starts_with(p) && m.len() > p.len());
        if !used {
            self.markers.remove(p);
        }
    }

    /// Text in key 1 of parameter `p` (`None` removes it).
    /// Text that is not one byte per UTF-16 unit, or over 1000 bytes,
    /// moves to `[128 + p].[1]`: key 0 = byte and unit counts, keys 1… =
    /// 1000-byte chunks (as record values, §13).
    pub fn set_text(&mut self, p: u32, s: Option<&str>) {
        self.kv.remove(&(vec![128 + p], 1));
        self.clear(&[128 + p, 1]);
        let Some(s) = s else {
            self.prune(&[128 + p]);
            return;
        };
        let b = encode_text(s);
        let units = s.encode_utf16().count();
        if b.len() == units && b.len() <= 1000 {
            self.put(&[128 + p], 1, b);
            return;
        }
        let mut head = (b.len() as u32).to_be_bytes().to_vec();
        head.extend((units as u32).to_be_bytes());
        if b.len() > 1000 {
            head.extend(4u32.to_be_bytes());
        }
        self.put(&[128 + p, 1], 0, head);
        for (i, c) in b.chunks(1000).enumerate() {
            self.put(&[128 + p, 1], i as u32 + 1, c.to_vec());
        }
    }

    /// Calculation of parameter `p`: keys 4 (`01 00`), 5 (source tokens)
    /// and 6 (compiled form) of `[128 + p].[5]`.
    pub fn set_calc(&mut self, p: u32, c: Option<&Calc>) {
        self.clear(&[128 + p, 5]);
        match c {
            Some(c) => {
                let path = [128 + p, 5];
                self.put(&path, 4, vec![1, 0]);
                self.put_cut(&path, 5, c.0.clone());
                self.put_cut(&path, 6, compiled(&c.0).unwrap_or_else(|_| c.0.clone()));
            }
            None => self.prune(&[128 + p]),
        }
    }

    /// Byte in key 3 of parameter `p`.
    fn set_byte(&mut self, p: u32, v: Option<u8>) {
        self.kv.remove(&(vec![128 + p], 3));
        match v {
            Some(v) => self.put(&[128 + p], 3, vec![v]),
            None => self.prune(&[128 + p]),
        }
    }

    /// The tree as file entries under `base`. Elements above 127 keep the
    /// spelling they were read with; new ones are spelled `00 xx` (128 +
    /// xx), as FileMaker spells every parameter node: it does not find a
    /// parameter spelled `80 xx` (checked in FileMaker 26).
    pub fn entries(&self, base: &[u32]) -> Vec<Entry> {
        let at = |rel: &[u32]| -> Vec<Vec<u8>> {
            let mut p = spelled(base);
            p.extend(rel.iter().map(|v| {
                self.spelling.get(v).cloned().unwrap_or_else(|| match *v {
                    0..128 => vec![*v as u8],
                    _ => ((*v - 128) as u16).to_be_bytes().to_vec(),
                })
            }));
            p
        };
        let entry = |path: Vec<Vec<u8>>, mut e: Entry| {
            e.path = path;
            e
        };
        let mut out: Vec<Entry> = self
            .markers
            .iter()
            .map(|m| entry(at(m), marker(&[])))
            .collect();
        for ((path, key), v) in &self.kv {
            out.push(entry(at(path), kv_item(*key, v.clone())));
        }
        for (path, key, v) in &self.long {
            out.push(Entry {
                path: at(path),
                item: write::encode(&Item::KvLong {
                    key: key.clone(),
                    data: v.clone(),
                }),
            });
        }
        out
    }
}

/// A key/value entry. Keys 128–215 with a 1-, 2-, 4-, 6- or 8-byte value
/// (134, Go to Layout's animation; 139 of the PDF steps) are spelled as
/// 2-byte path integers (`0B 00 06`) as in the templates; other values
/// (a path list in key 130) and keys from 216 up use one byte (`06 82
/// len`), as FileMaker 26 writes them.
fn kv_item(key: u32, data: Vec<u8>) -> Entry {
    let n = data.len();
    if !(128..216).contains(&key) || !matches!(n, 1 | 2 | 4 | 6 | 8) {
        return kv_entry(&[], key, data);
    }
    let mut item = vec![if n == 1 { 0x09 } else { 0x09 + (n / 2) as u8 }];
    item.extend(path_elem(key).iter().map(|b| b & 0x7F));
    item.extend(data);
    Entry {
        path: Vec::new(),
        item,
    }
}

/// Default options of a new step (the most common value in the templates,
/// or the one the specs give).
fn default_options(step: u16) -> u32 {
    match step {
        id::PERFORM_SCRIPT => 0x40,
        // SCR-11 §2.1: the current layout, no flag.
        id::GO_TO_LAYOUT => 0,
        id::GO_TO_RECORD | id::GO_TO_PORTAL_ROW | id::PAUSE_RESUME => 0x2,
        // Go to Related Record; the window steps with one option (SCR-16
        // §2.2); Set Dictionary (SCR-12 §2.7).
        74 | 29 | 30 | 31 | 92 | 97 | 166 | id::NEW_WINDOW | 209 => 0x2,
        // Cut, Copy, Clear, Check Selection and Paste, « select entire
        // contents » (SCR-12 §2.1); Paste also without style.
        46 | 47 | 49 | 18 => 0x1000,
        48 => 0x1200,
        id::PERFORM_FIND_REPLACE => 0x80,
        // « Rafraîchir : Toujours » (SCR-10).
        id::LOOP => 0x100,
        id::INSTALL_MENU_SET => 0x8,
        // Create folders (SCR-24 §2.5).
        132 => 0x200,
        id::SET_FIELD_BY_NAME => 0x800_0000,
        id::GO_TO_FIELD | id::SET_FIELD => 0x1,
        id::INSERT_TEXT => 0x5,
        id::DELETE_RECORD | id::REVERT_RECORD | id::COMMIT | id::OMIT_MULTIPLE => 0x80,
        id::SORT => 0x80,
        id::SET_VARIABLE | id::SHOW_CUSTOM_DIALOG => 0x4,
        id::SET_ERROR_CAPTURE | id::SET_REVERT_ON_ERROR => opt::SWITCH | opt::ON,
        id::ALLOW_USER_ABORT => opt::SWITCH,
        _ => 0,
    }
}

/// Where another file has what a step names: each `None` when it has not.
pub trait Renumber {
    /// Always a calculation: what is missing there is the caller's to
    /// report.
    fn calc(&self, c: &Calc) -> Calc;
    fn field(&self, f: FieldRef) -> Option<FieldRef>;
    fn script(&self, id: u32) -> Option<u32>;
    fn layout(&self, id: u32) -> Option<u32>;
    fn value_list(&self, id: u32) -> Option<u32>;
}

fn set_bit(o: &mut u32, bit: u32, on: bool) {
    if on {
        *o |= bit;
    } else {
        *o &= !bit;
    }
}

/// The plain text of a calculation that is a single text literal.
fn literal(c: &Calc) -> Option<String> {
    crate::calc::literal(&c.0)
}

/// `04 03 D0 hi lo`: a table occurrence slot.
fn to_slot(to: u32) -> Vec<u8> {
    let mut out = vec![4, 3, 0xD0];
    out.extend((to.saturating_sub(128) as u16).to_be_bytes());
    out
}

/// `len n path-int`: an object id slot, `n` the path integer's length
/// (`02 01 7F` = 127, `03 02 80 00` = 128, as FileMaker 26 writes them).
fn id_slot(v: u32) -> Vec<u8> {
    let r = id_ref(v);
    let mut out = vec![r.len() as u8];
    out.extend(r);
    out
}

/// Key 16 of Show Custom Dialog's parameter 1 or 2 (SCR-21 v1.1
/// §2.3.1): record bytes 6–19 for target `t`; fillers zero.
fn dialog_target_bytes(t: &Target) -> Option<Vec<u8>> {
    let mut b = vec![0; 14];
    match t {
        Target::Field(f) => {
            b[..5].copy_from_slice(&to_slot(f.to));
            let s = id_slot(f.field);
            b.get_mut(6..6 + s.len())?.copy_from_slice(&s);
            b[12..].copy_from_slice(&f.repetition.max(1).to_be_bytes());
        }
        Target::Variable(_) => {
            b[..3].copy_from_slice(&[2, 1, 0]);
            b[6..9].copy_from_slice(&[2, 1, 0x20]);
            b[12..].copy_from_slice(&[0, 1]);
        }
        Target::None => return None,
    }
    Some(b)
}

impl Step {
    /// A new step with FileMaker's default options and parameters. The
    /// record carries the options, so [`Step::sync`] sees the typed
    /// parameters as decoded from them.
    pub fn new(step: u16) -> Step {
        let mut s = Step {
            id: step,
            enabled: true,
            options: default_options(step),
            raw: vec![0; STEP_LEN],
            ..Default::default()
        };
        // An empty reference (SCH-08 v1.5 §2.7).
        if step == id::INSTALL_MENU_SET {
            s.raw[6..9].copy_from_slice(&[2, 1, 0]);
        }
        s.raw[20..22].copy_from_slice(&step.to_be_bytes());
        s.raw[24..28].copy_from_slice(&s.options.to_be_bytes());
        s.decode();
        // Its default destination is a stored value.
        if step == id::GO_TO_RECORD {
            s.rewrite();
        }
        s
    }

    /// The step as another file writes it. `None` when that file misses
    /// something it names, or when it stores what is not known to be free
    /// of references: a wrong target is worse than none.
    pub fn renumbered(&self, m: &dyn Renumber) -> Option<Step> {
        // A script or a window of another file (data source, key `20`).
        if self.raw_params.kv.contains_key(&(Vec::new(), 0x20)) {
            return None;
        }
        let mut s = self.clone();
        s.pad();
        let calc = |c: &mut Calc| *c = m.calc(c);
        let opt = |c: &mut Option<Calc>| c.iter_mut().for_each(calc);
        let field = |f: &mut Option<FieldRef>| -> Option<()> {
            if let Some(f) = f {
                *f = m.field(*f)?;
            }
            Some(())
        };
        let target = |t: &mut Target| -> Option<()> {
            if let Target::Field(f) = t {
                *f = m.field(*f)?;
            }
            Some(())
        };
        match &mut s.params {
            StepParams::Comment(_)
            | StepParams::Switch(_)
            | StepParams::Commit { .. }
            | StepParams::Mode { .. }
            | StepParams::RefreshWindow { .. } => {}
            StepParams::Condition(c) | StepParams::ExitScript(c) | StepParams::Pause(c) => opt(c),
            StepParams::PerformScript { script, parameter } => {
                *script = Some(m.script((*script)?)?);
                opt(parameter);
            }
            StepParams::SetVariable {
                value, repetition, ..
            } => {
                opt(value);
                opt(repetition);
            }
            StepParams::SetField {
                field: f,
                value,
                repetition,
            } => {
                field(f)?;
                opt(value);
                opt(repetition);
            }
            StepParams::InsertText { target: t, .. } => target(t)?,
            StepParams::GoToLayout { dest, .. } => match dest {
                LayoutDest::Current | LayoutDest::Original => {}
                LayoutDest::Layout(l) => *l = m.layout(*l)?,
                LayoutDest::NameByCalc(c) | LayoutDest::NumberByCalc(c) => calc(c),
            },
            StepParams::GoToRecord { dest, .. } => {
                if let RecordDest::ByCalc(c) = dest {
                    calc(c);
                }
            }
            StepParams::GoToField { field: f, .. } => {
                field(f)?;
                if let Some(c) = s.raw_params.calc(10) {
                    s.raw_params.set_calc(10, Some(&m.calc(&c)));
                }
            }
            StepParams::GoToObject { name, repetition } => {
                opt(name);
                opt(repetition);
            }
            StepParams::ShowCustomDialog {
                title,
                message,
                buttons,
                inputs,
            } => {
                opt(title);
                opt(message);
                buttons.iter_mut().for_each(|b| opt(&mut b.label));
                for i in inputs {
                    target(&mut i.target)?;
                    opt(&mut i.label);
                }
            }
            StepParams::Records { count, .. } => opt(count),
            StepParams::Find { requests, .. } => {
                for (f, _) in requests.iter_mut().flat_map(|q| &mut q.criteria) {
                    *f = m.field(*f)?;
                }
            }
            StepParams::Sort { keys, .. } => {
                for k in keys {
                    let f = m.field(k.at())?;
                    (k.to, k.field) = (f.to, f.field);
                    if let Some((to, field)) = &mut k.summary {
                        let f = m.field(FieldRef {
                            to: *to,
                            field: *field,
                            repetition: 1,
                        })?;
                        (*to, *field) = (f.to, f.field);
                    }
                    if let SortOrder::Custom(v) | SortOrder::CustomReversed(v) = &mut k.order {
                        *v = m.value_list(*v)?;
                    }
                }
            }
            StepParams::None | StepParams::Other => {
                // Texts, numbers and calculations of the parameters, and
                // the step's own identifiers (`D8`, `D9`).
                let known = |(path, key): &(Vec<u32>, u32)| match path[..] {
                    [] => matches!(key, 216 | 217),
                    [128..=u32::MAX] => matches!(key, 0 | 1 | 3),
                    // Keys 5 and 6 whole, or cut.
                    [128..=u32::MAX, 5] => matches!(key, 4..=6),
                    [128..=u32::MAX, 5, 5 | 6] => true,
                    _ => false,
                };
                if !s.raw_params.long.is_empty() || !s.raw_params.kv.keys().all(known) {
                    return None;
                }
                let params: BTreeSet<u32> = (s.raw_params.kv.keys())
                    .filter(|(path, _)| path.len() == 2)
                    .map(|(path, _)| path[0] - 128)
                    .collect();
                for p in params {
                    let c = s.raw_params.calc(p).map(|c| m.calc(&c));
                    s.raw_params.set_calc(p, c.as_ref());
                }
                if s.inline_id().is_some_and(|id| id != 0) {
                    return None;
                }
                if let Some(f) = s.inline_field() {
                    let f = m.field(f)?;
                    s.set_inline_field(Some(f));
                }
            }
        }
        s.sync();
        Some(s)
    }

    fn pad(&mut self) {
        self.raw.resize(STEP_LEN.max(self.raw.len()), 0);
    }

    /// Inline object id at byte 6 (layout, script); the rest of the slot
    /// keeps its bytes.
    fn set_inline_id(&mut self, v: Option<u32>) {
        self.pad();
        match v {
            Some(v) => {
                let s = id_slot(v);
                self.raw[6..6 + s.len()].copy_from_slice(&s);
            }
            None => self.raw[6..12].fill(0),
        }
    }

    /// Inline field: TO at byte 6, field at 12, repetition at 18.
    fn set_inline_field(&mut self, f: Option<FieldRef>) {
        self.pad();
        // Bytes between the slots are left as they are (uninitialised in
        // FileMaker's files).
        if f.is_none() {
            self.raw[6..20].fill(0);
        }
        if let Some(f) = f {
            let t = to_slot(f.to);
            self.raw[6..11].copy_from_slice(&t);
            let s = id_slot(f.field);
            self.raw[12..12 + s.len()].copy_from_slice(&s);
            self.raw[18..20].copy_from_slice(&f.repetition.to_be_bytes());
        }
    }

    /// Writes the typed parameters ([`Step::params`]), the enabled flag and
    /// the options into the record ([`Step::raw`]) and the parameter tree
    /// ([`Step::raw_params`]). A step whose typed parameters still match
    /// its bytes is left as is.
    pub fn sync(&mut self) {
        self.pad();
        let mut fresh = self.clone();
        fresh.options =
            u32::from_be_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]]);
        fresh.arg = u16::from_be_bytes([self.raw[22], self.raw[23]]);
        fresh.decode();
        if fresh.params != self.params {
            self.write_params();
        }
        self.write_record();
    }

    /// Writes the typed parameters even when they look unchanged (tests:
    /// the encoders must give back the decoded bytes).
    pub fn rewrite(&mut self) {
        self.pad();
        self.write_params();
        self.write_record();
    }

    fn write_record(&mut self) {
        // FileMaker 26 applies a stored sort order or stored requests only
        // with both bits (seen: with `RESTORE` alone the sort does nothing
        // and the finds give 400).
        if matches!(
            self.id,
            id::SORT | id::ENTER_FIND_MODE | id::PERFORM_FIND | 126 | 127
        ) && self.options & opt::RESTORE != 0
        {
            self.options |= 0x8000;
        }
        let signed = if self.enabled {
            self.id as i16
        } else {
            -(self.id as i16)
        };
        self.raw[20..22].copy_from_slice(&signed.to_be_bytes());
        self.raw[22..24].copy_from_slice(&self.arg.to_be_bytes());
        let mut o = self.options;
        if self.breakpoint {
            o |= opt::BREAKPOINT;
        }
        self.raw[24..28].copy_from_slice(&o.to_be_bytes());
    }

    fn write_params(&mut self) {
        let params = self.params.clone();
        let mut o = self.options;
        let p = &mut self.raw_params;
        // A new step gets what FileMaker 26 writes by default; a stored one
        // without it (older files) stays without it.
        let fresh = p.kv.is_empty();
        let mut calc = false;
        match &params {
            StepParams::Comment(t) => {
                p.set_text(0, (!t.is_empty()).then_some(t.as_str()));
                set_bit(&mut o, 0x4, !t.is_empty());
            }
            // Older files have no [`opt::SWITCH`]: a new step has it.
            StepParams::Switch(on) => set_bit(&mut o, opt::ON, *on),
            StepParams::Condition(c) => {
                p.set_calc(0, c.as_ref());
                calc = c.is_some();
            }
            StepParams::PerformScript { script, parameter } => {
                p.set_calc(0, parameter.as_ref());
                calc = parameter.is_some();
                o |= 0x40;
                let s = *script;
                self.set_inline_id(s);
            }
            StepParams::ExitScript(c) => {
                p.set_calc(0, c.as_ref());
                calc = c.is_some();
            }
            StepParams::SetVariable {
                name,
                value,
                repetition,
            } => {
                p.set_text(0, Some(name));
                p.set_calc(1, value.as_ref());
                let one = crate::scripts::default_repetition();
                let one = (fresh || p.calc(2).is_some()).then_some(one);
                let rep = repetition.as_ref().or(one);
                p.set_calc(2, rep);
                calc = value.is_some() || rep.is_some();
            }
            StepParams::SetField {
                field,
                value,
                repetition,
            } => {
                p.set_calc(0, value.as_ref());
                p.set_calc(10, repetition.as_ref());
                calc = value.is_some() || repetition.is_some();
                set_bit(&mut o, 0x1, field.is_some());
                let f = *field;
                self.set_inline_field(f);
            }
            StepParams::InsertText {
                target,
                text,
                select,
            } => {
                p.set_text(0, Some(text));
                set_bit(&mut o, opt::SELECT, *select);
                let (var, field) = match target {
                    Target::Variable(v) => (Some(v.clone()), None),
                    Target::Field(f) => (None, Some(*f)),
                    Target::None => (None, None),
                };
                p.set_text(32, var.as_deref());
                o |= 0x1;
                if var.is_none() {
                    self.set_inline_field(field);
                } else {
                    // As FileMaker writes a variable target: slots `01 00`
                    // and `01 20` (parameter 32), repetition 1.
                    self.raw[6..9].copy_from_slice(&[2, 1, 0]);
                    self.raw[12..15].copy_from_slice(&[2, 1, 0x20]);
                    self.raw[18..20].copy_from_slice(&[0, 1]);
                }
            }
            StepParams::GoToLayout { dest, animation } => {
                if *animation != 0 || p.kv.contains_key(&(vec![], 134)) {
                    p.put(&[], 134, animation.to_be_bytes().to_vec());
                }
                // By calculation the reference is empty, not absent (`02 01
                // 00`, SCR-11 §2.1).
                let (arg, layout, c) = match dest {
                    LayoutDest::Current => (0, None, None),
                    LayoutDest::Original => (1, None, None),
                    LayoutDest::NameByCalc(c) => (3, Some(0), Some(c)),
                    LayoutDest::NumberByCalc(c) => (4, Some(0), Some(c)),
                    LayoutDest::Layout(l) => (5, Some(*l), None),
                };
                // Parameter 5, where FileMaker writes it (and reads it).
                p.set_calc(0, None);
                p.set_calc(5, c);
                calc = c.is_some();
                // 0x8 marks a reference; FileMaker 26 also sets 0x2 (older
                // templates have 0x8 alone, kept when present). The current
                // layout has neither.
                let older = o & 0xA == 0x8;
                set_bit(&mut o, 0x8, layout.is_some());
                set_bit(&mut o, 0x2, arg != 0 && !(older && arg == 5));
                self.arg = arg;
                self.set_inline_id(layout);
            }
            StepParams::GoToRecord {
                dest,
                exit_after_last,
                dialog,
            } => {
                let (arg, c) = match dest {
                    RecordDest::First => (1, None),
                    RecordDest::Last => (2, None),
                    RecordDest::Previous => (3, None),
                    RecordDest::Next => (4, None),
                    RecordDest::ByCalc(c) => (5, Some(c)),
                };
                p.set_calc(0, c);
                // For every destination (SCR-01 §2.5).
                if fresh || c.is_some() {
                    p.put(&[128], 3, vec![0xFF; 4]);
                }
                calc = c.is_some();
                set_bit(&mut o, opt::EXIT_AFTER_LAST, *exit_after_last);
                set_bit(&mut o, opt::NO_DIALOG, !*dialog);
                self.arg = arg;
            }
            StepParams::GoToField { field, select } => {
                set_bit(&mut o, opt::SELECT, *select);
                set_bit(&mut o, 0x1, field.is_some());
                calc = p.calc(10).is_some();
                let f = *field;
                self.set_inline_field(f);
            }
            StepParams::GoToObject { name, repetition } => {
                p.set_calc(0, name.as_ref());
                p.set_calc(1, repetition.as_ref());
                calc = name.is_some() || repetition.is_some();
            }
            StepParams::ShowCustomDialog {
                title,
                message,
                buttons,
                inputs,
            } => {
                p.set_calc(0, title.as_ref());
                p.set_calc(1, message.as_ref());
                // SCR-21 v1.1 §2.3.1: labels at 2–4, « mot de passe » in
                // key 3 of 0–2, targets 2 and 3 in key 16 of 1 and 2, a
                // variable's name at 32 + n.
                for (n, i) in (0u32..).zip(inputs.iter()) {
                    let used = i.target != Target::None;
                    p.set_calc(2 + n, i.label.as_ref().filter(|_| used));
                    p.set_byte(n, used.then_some(u8::from(i.password)));
                    let var = match &i.target {
                        Target::Variable(v) => Some(v.as_str()),
                        _ => None,
                    };
                    p.set_text(32 + n, var);
                    if n > 0 {
                        p.kv.remove(&(vec![128 + n], 16));
                        if let Some(b) = dialog_target_bytes(&i.target) {
                            p.put(&[128 + n], 16, b);
                        }
                    }
                }
                for i in 0..3u32 {
                    let b = buttons.get(i as usize);
                    let label = b.and_then(|b| b.label.as_ref());
                    p.set_calc(5 + i, label);
                    p.set_text(i, label.and_then(literal).as_deref());
                    // `00` for a button not used too (SCR-21 D05).
                    if fresh || label.is_some() || p.byte(3 + i).is_some() {
                        p.set_byte(3 + i, Some(u8::from(b.is_some_and(|b| b.commit))));
                    }
                }
                calc = true;
                let first = &inputs[0].target;
                set_bit(&mut o, 0x1, *first != Target::None);
                match first {
                    Target::Field(f) => self.set_inline_field(Some(*f)),
                    Target::Variable(_) => {
                        // As Insert Text writes a variable target.
                        self.set_inline_field(None);
                        self.raw[6..9].copy_from_slice(&[2, 1, 0]);
                        self.raw[12..15].copy_from_slice(&[2, 1, 0x20]);
                        self.raw[18..20].copy_from_slice(&[0, 1]);
                    }
                    Target::None => self.set_inline_field(None),
                }
            }
            StepParams::Records { dialog, count } => {
                p.set_calc(0, count.as_ref());
                calc = count.is_some();
                set_bit(&mut o, opt::NO_DIALOG, !*dialog);
            }
            StepParams::Commit {
                dialog,
                skip_validation,
                force,
            } => {
                set_bit(&mut o, opt::NO_DIALOG, !*dialog);
                set_bit(&mut o, opt::SKIP_VALIDATION, *skip_validation);
                set_bit(&mut o, opt::FORCE_COMMIT, *force);
            }
            StepParams::Find {
                pause,
                restore,
                requests,
            } => {
                set_bit(&mut o, opt::PAUSE, *pause);
                set_bit(&mut o, opt::RESTORE, *restore);
                p.clear(&[6, 6]);
                p.clear(&[6, 5]);
                if !requests.is_empty() {
                    // The numbers of the requests, as a set of records: one
                    // is an empty entry, two are `00000006` (SCR-15 §2.4).
                    let numbers = (1..=requests.len() as u32).collect();
                    for (k, v) in fmstore::postings::set_entries(&numbers) {
                        if let Some(k) = fmstore::tables::parse_key_number(&k) {
                            p.put(&[6, 5], k, v);
                        }
                    }
                    p.put(&[6, 6], 0, len_int(requests.len() as u64));
                    for (r, q) in requests.iter().enumerate() {
                        let path = vec![6, 6, r as u32 + 1];
                        p.markers.insert(path.clone());
                        if q.omit {
                            p.put(&path, 0, Vec::new());
                        }
                        for (f, t) in &q.criteria {
                            let mut key = vec![0];
                            key.extend(&to_slot(f.to)[1..]);
                            key.extend(&id_slot(f.field)[1..]);
                            p.long.push((path.clone(), key, encode_text(t)));
                        }
                    }
                }
            }
            StepParams::Mode { pause } => set_bit(&mut o, opt::PAUSE, *pause),
            StepParams::Pause(c) => {
                p.set_calc(0, c.as_ref());
                calc = c.is_some();
                self.arg = u16::from(calc);
                o |= 0x2;
            }
            StepParams::Sort {
                dialog,
                restore,
                keys,
            } => {
                set_bit(&mut o, opt::NO_DIALOG, !*dialog);
                set_bit(&mut o, opt::RESTORE, *restore);
                // Stored keys that read the same are kept as they are (a
                // value-list key of FileMaker's templates holds `00`).
                let old = p.get(&[], 10);
                let same = (old.as_ref()).is_some_and(|b| crate::scripts::sort_spec(b) == *keys);
                if !same {
                    p.kv.remove(&(vec![], 10));
                    if !keys.is_empty() {
                        let mut b = crate::graph::sort_bytes(keys);
                        // The order's options stay (FND-D2 R1).
                        if let Some(o) = old.as_ref().and_then(|o| o.get(..2)) {
                            b[..2].copy_from_slice(o);
                        }
                        p.put(&[], 10, b);
                    }
                }
            }
            StepParams::RefreshWindow {
                flush_joins,
                flush_external,
            } => {
                set_bit(&mut o, opt::FLUSH_JOINS, *flush_joins);
                set_bit(&mut o, opt::FLUSH_EXTERNAL, *flush_external);
            }
            StepParams::None | StepParams::Other => {}
        }
        if !matches!(params, StepParams::None | StepParams::Other) {
            set_bit(&mut o, opt::CALC, calc);
        }
        self.options = o;
    }
}

/// `step` as `fmstore::menus::set_item_action` takes it (SCH-08 v1.8
/// §2.13): its 28-byte record and its options, keys relative to its node.
/// `None` when a menu item cannot keep it: it names a field, a layout or
/// another object whose place in the item is not known.
pub fn menu_action_items(step: &Step) -> Option<([u8; STEP_LEN], Vec<fmstore::tree::Item>)> {
    use fmstore::{stream::Event, tree::ItemKey};
    let mut s = step.clone();
    s.sync();
    // An empty reference (Install Menu Set with no set, Go to Layout by
    // calculation) names no object: nothing to place.
    if s.id != id::PERFORM_SCRIPT && s.inline_id() == Some(0) {
        s.raw[6..20].fill(0);
    }
    let record = s.raw.get(..STEP_LEN)?.try_into().ok()?;
    if !fmstore::menus::step_fits(&record) {
        return None;
    }
    let mut out = Vec::new();
    // (The step's own node is the item's, already there.)
    let entries = s.raw_params.entries(&[]);
    for e in entries
        .into_iter()
        .filter(|e| !e.path.is_empty() || e.item != [0x80])
    {
        for i in fmstore::stream::decode(&e.item).ok()? {
            let mut full = e.path.clone();
            match i.event {
                Event::Marker => out.push((ItemKey::marker(full), Vec::new())),
                Event::Value { key, value, .. } => {
                    full.push(key);
                    out.push((ItemKey::value(full), value));
                }
                _ => return None,
            }
        }
    }
    Some((record, out))
}

/// The jump targets of the block steps (SCR-10 §2.2), by
/// [`fmstore::scripts::link_branches`]: If and Else If → the next branch
/// or End If, Else → End If, End If 0, Loop and Exit Loop If → End Loop,
/// End Loop → Loop, Open / Commit Transaction → the Commit. Disabled
/// steps are left out of the structure; a step of an unclosed block gets
/// [`UNLINKED`].
pub fn branch_targets(steps: &[Step]) -> Vec<u16> {
    use fmstore::scripts as fs;
    let block = [
        fs::IF,
        fs::ELSE_IF,
        fs::ELSE,
        fs::END_IF,
        fs::LOOP,
        fs::EXIT_LOOP_IF,
        fs::END_LOOP,
        fs::OPEN_TRANSACTION,
        fs::COMMIT_TRANSACTION,
    ];
    let mut clean: Vec<fs::Step> = steps
        .iter()
        .map(|s| {
            let linked = s.enabled && block.contains(&s.id);
            fs::Step {
                code: if linked { s.id } else { 0 },
                param: UNLINKED,
                ..fs::Step::default()
            }
        })
        .collect();
    fs::link_branches(&mut clean);
    clean.into_iter().map(|s| s.param).collect()
}

/// [`branch_targets`] of a step that is not linked.
pub const UNLINKED: u16 = u16::MAX;

/// Writes [`branch_targets`] into bytes 22–23 of the block steps; the
/// steps of an unclosed block keep theirs. Key 3 of parameter 0 holds a
/// second position (SCR-D8 R12, R13): Else If's End If, and for Go to
/// Record and Go to Portal Row the End Loop of the loop around them,
/// `FFFFFFFF` outside one. FileMaker reads a missing one as 0 and goes on
/// from there.
pub fn block_links(steps: &mut [Step]) {
    let targets = branch_targets(steps);
    // The End Loop is where an Exit Loop If in the same place goes.
    let mut exits = steps.to_vec();
    for s in &mut exits {
        if matches!(s.id, id::GO_TO_RECORD | id::GO_TO_PORTAL_ROW) {
            s.id = id::EXIT_LOOP_IF;
        }
    }
    let exits = branch_targets(&exits);
    for i in 0..steps.len() {
        let mut t = targets[i];
        if t != UNLINKED {
            steps[i].arg = t;
        }
        let second = match steps[i].id {
            id::ELSE_IF if t != UNLINKED => {
                while let Some(s) = steps.get(usize::from(t))
                    && matches!(s.id, id::ELSE_IF | id::ELSE)
                {
                    t = targets[usize::from(t)];
                }
                t
            }
            id::GO_TO_RECORD | id::GO_TO_PORTAL_ROW if steps[i].enabled => exits[i],
            _ => continue,
        };
        let v = match second {
            UNLINKED => u32::MAX,
            t => t.into(),
        };
        steps[i].raw_params.put(&[128], 3, v.to_be_bytes().to_vec());
    }
}

/// The step list (28-byte records, the last one's trailing zeros trimmed)
/// and the parameter nodes of `script`, as entries under `[17].[5].[S]`.
/// A step keeps its number (bytes 0–3) and its parameter node
/// `[S].[5].[n]` (SCR-01 v1.2 §2.3: FileMaker does not renumber on
/// save); a step without one, or sharing one with an earlier step, gets
/// the next unused number and a new UUID. Returns the entries and the
/// highest number used (key 0 of `[S].[5]`).
pub fn step_entries(script: &Script) -> (Vec<Entry>, u32) {
    let s = script.id;
    let mut steps = script.steps.clone();
    block_links(&mut steps);
    let mut used = BTreeSet::new();
    let kept: Vec<Option<u32>> = steps
        .iter()
        .map(|st| step_number(&st.raw).filter(|&m| m > 0 && used.insert(m)))
        .collect();
    let mut last = used.last().copied().unwrap_or(0);
    let mut list = Vec::new();
    let mut out = Vec::new();
    for (st, kept) in steps.iter_mut().zip(kept) {
        st.sync();
        let n = kept.unwrap_or_else(|| {
            last += 1;
            last
        });
        if kept.is_none() {
            st.raw_params.kv.remove(&(vec![], 217));
            st.raw_params
                .put(&[], 216, fresh_uuid(((s as u64) << 32) | n as u64));
        }
        let slot = id_slot(n);
        st.raw[..4].fill(0);
        st.raw[..slot.len()].copy_from_slice(&slot);
        let mut r = st.raw.clone();
        r.resize(STEP_LEN, 0);
        list.extend(r);
        out.extend(st.raw_params.entries(&[17, 5, s, 5, n]));
    }
    // The last record keeps its stored length, at least up to its last
    // non-zero byte (FileMaker trims trailing zeros in some files only).
    let keep = script.steps.last().map_or(0, |s| s.raw.len());
    let mut trimmed = list.len();
    while trimmed > 0 && list[trimmed - 1] == 0 {
        trimmed -= 1;
    }
    let full = list.len();
    list.truncate(trimmed.max(full.saturating_sub(STEP_LEN) + keep).min(full));
    if list.len() > 1000 {
        let p = [17, 5, s, 4];
        out.push(marker(&p));
        out.push(kv_entry(&p, 0, (list.len() as u32).to_be_bytes().to_vec()));
        for (i, c) in list.chunks(1000).enumerate() {
            out.push(kv_entry(&p, i as u32 + 1, c.to_vec()));
        }
    } else if !list.is_empty() {
        out.push(kv_entry(&[17, 5, s], 4, list));
    }
    if !steps.is_empty() {
        out.push(marker(&[17, 5, s, 5]));
        // The step count as an id (`02 80 0C` = 140), not a len-int.
        out.push(kv_entry(&[17, 5, s, 5], 0, id_ref(last)));
    }
    (out, last)
}

fn kvl(path: &[u32], key: Vec<u8>, data: Vec<u8>) -> Entry {
    Entry {
        path: spelled(path),
        item: write::encode(&Item::KvLong { key, data }),
    }
}

/// (key, value) of a byte-string-key entry.
fn entry_kvl(e: &Entry) -> Option<(Vec<u8>, Vec<u8>)> {
    match crate::chunk::parse(&e.item).ok()?.first()? {
        crate::Chunk::KvLong { key, data } => Some((key.to_vec(), data.to_vec())),
        _ => None,
    }
}

/// Rebuilds `file` with `scripts`, the whole script list in display order.
/// Scripts equal to the file's keep their bytes; edited ones get a new
/// step list and parameter nodes (and name); new ones (ids the file does
/// not have) get catalog entries `[17].[1].[7].[S]`, a position in
/// `[17].[1].[3]`, a name index entry `[17].[1].[1]` (the key of
/// `fmstore::tables::collation_key`) and a script node `[17].[5].[S]` modelled on
/// what FileMaker writes for a new script; scripts missing from the list
/// are deleted. When scripts are added, deleted or renamed, `[17].[1]` key 8
/// is recomputed ([`catalog_digest`]); otherwise it is kept. In a file where
/// a script has the full-access flag they cannot be: refused.
pub fn save_scripts(file: &File, scripts: &[Script]) -> Result<Vec<u8>, Error> {
    let old = crate::scripts::scripts(file)?;
    // Nothing to write: the file as it is (a rewrite costs seconds on a
    // large file).
    if old == scripts {
        return Ok(file.bytes().to_vec());
    }
    let mut entries = write::entries_to_rewrite(file)?;
    // Their ids and names, in any order.
    let set = |s: &[Script]| {
        let one = |s: &Script| (s.id, s.name.clone());
        s.iter().map(one).collect::<BTreeSet<(u32, String)>>()
    };
    let changed = set(scripts) != set(&old);
    // Not supported beside a script with full access.
    if changed && entries.iter().any(full_access) {
        return Err(Error::Security(
            fmstore::scripts::FULL_ACCESS_REFUSED.into(),
        ));
    }
    let olds: BTreeMap<u32, &Script> = old.iter().map(|s| (s.id, s)).collect();
    let news: BTreeSet<u32> = scripts.iter().map(|s| s.id).collect();
    let mut add: Vec<Entry> = Vec::new();
    let in_script =
        |e: &Entry, s: u32| ipath(e).is_some_and(|p| p.len() >= 3 && p[..3] == [17, 5, s]);
    // Catalog keys copied onto new scripts: user, account, timestamp.
    let mut meta: Vec<(u32, Vec<u8>)> = Vec::new();
    for e in &entries {
        if ipath(e).as_deref() == Some(&[17, 1])
            && let Some((k, v)) = entry_kv(e)
            && k >= 31873
        {
            meta.push((k, v));
        }
    }
    // Deleted scripts.
    for o in &old {
        if news.contains(&o.id) {
            continue;
        }
        let idv = id_ref(o.id);
        entries.retain(|e| {
            let p = ipath(e);
            !(in_script(e, o.id)
                || p.as_deref()
                    .is_some_and(|p| p.starts_with(&[17, 1, 7, o.id]))
                || p.as_deref() == Some(&[17, 1, 1]) && entry_kvl(e).is_some_and(|(_, v)| v == idv))
        });
    }
    for s in scripts {
        match olds.get(&s.id) {
            Some(o) if *o == s => {}
            Some(o) => {
                if o.name != s.name {
                    rename(&mut entries, &mut add, s);
                }
                // « Include in the Scripts menu » changed: `F0` of the
                // entry and of its catalog copy, absent when 0 (SCR-01
                // §2.1).
                if o.options != s.options {
                    let (sp, cp) = ([17, 5, s.id], [17, 1, 7, s.id]);
                    entries.retain(|e| {
                        let at = ipath(e).is_some_and(|p| p == sp || p == cp);
                        !(at && entry_kv(e).is_some_and(|(k, _)| k == 240))
                    });
                    if s.options != 0 {
                        for p in [&sp[..], &cp[..]] {
                            add.push(kv_entry(p, 240, s.options.to_be_bytes().to_vec()));
                        }
                    }
                }
                if o.steps != s.steps {
                    entries.retain(|e| {
                        let Some(p) = ipath(e) else { return true };
                        let list = p.as_slice() == [17, 5, s.id]
                            && entry_kv(e).is_some_and(|(k, _)| k == 4);
                        let sub = p.len() >= 4 && p[..3] == [17, 5, s.id] && matches!(p[3], 4 | 5);
                        !(list || sub)
                    });
                    add.extend(step_entries(s).0);
                }
            }
            None => {
                let sp = [17, 5, s.id];
                add.push(marker(&sp));
                add.extend(value_entries(&spelled(&sp), 16, &s.name));
                // Key `13`: scripts only, not folders, folder ends and
                // separators (SCR-01 §2.1).
                if !s.is_folder() && !s.is_separator() {
                    add.push(kv_entry(&sp, 19, vec![0; 4]));
                }
                add.push(kv_entry(&sp, 216, fresh_uuid(s.id as u64)));
                add.push(kv_entry(&sp, 252, vec![1, 1]));
                if s.options != 0 {
                    add.push(kv_entry(&sp, 240, s.options.to_be_bytes().to_vec()));
                }
                for (k, v) in &meta {
                    add.push(kv_entry(&sp, *k, v.clone()));
                }
                add.extend(step_entries(s).0);
                let cp = [17, 1, 7, s.id];
                add.push(marker(&cp));
                add.extend(value_entries(&spelled(&cp), 16, &s.name));
                if s.options != 0 {
                    add.push(kv_entry(&cp, 240, s.options.to_be_bytes().to_vec()));
                }
                let k = fmstore::tables::collation_key(&s.name).0;
                add.push(kvl(&[17, 1, 1], k, id_ref(s.id)));
            }
        }
    }
    // Display order, count and last id when the list changed.
    let ids: Vec<u32> = scripts.iter().map(|s| s.id).collect();
    let old_ids: Vec<u32> = old.iter().map(|s| s.id).collect();
    if ids != old_ids {
        let (mut last, mut counter) = (0, 0);
        entries.retain(|e| {
            let p = ipath(e);
            if p.as_deref() == Some(&[17, 1])
                && let Some((k, v)) = entry_kv(e)
            {
                if k == 0 {
                    last = read_id_ref(&v).unwrap_or(0);
                }
                if k == 252 {
                    counter = read_len_int(&v).unwrap_or(0);
                }
                return !matches!(k, 0 | 4 | 252);
            }
            !(p.as_deref() == Some(&[17, 1, 3]) && e.item.first() != Some(&0x80))
        });
        if !entries
            .iter()
            .any(|e| ipath(e).as_deref() == Some(&[17, 1, 3]))
        {
            add.push(marker(&[17, 1, 3]));
        }
        for (i, sid) in ids.iter().enumerate() {
            add.push(kvl(
                &[17, 1, 3],
                (i as u32 + 1).to_be_bytes().to_vec(),
                id_ref(*sid),
            ));
        }
        let max = ids.iter().copied().max().unwrap_or(0).max(last);
        add.push(kv_entry(&[17, 1], 0, id_ref(max)));
        add.push(kv_entry(&[17, 1], 252, len_int(counter + 1)));
        add.push(kv_entry(
            &[17, 1],
            4,
            (ids.len() as u32).to_be_bytes().to_vec(),
        ));
    }
    // Every node has a marker: a file with no script yet has none for the
    // name index and the catalog members (FileMaker's consistency check
    // calls such a file damaged).
    for node in [[17, 1, 1], [17, 1, 7]] {
        let under = |e: &Entry| ipath(e).is_some_and(|p| p.starts_with(&node));
        let marked = |e: &Entry| ipath(e).as_deref() == Some(&node[..]) && e.item == [0x80];
        if add.iter().any(under) && !entries.iter().chain(&add).any(marked) {
            add.push(marker(&node));
        }
    }
    entries.extend(add);
    // SCR-01 v1.2 §2.6: key 8 does not cover steps or order: kept unless
    // scripts were added, deleted or renamed. (The spec leaves names out as
    // well, but every file FileMaker wrote has their digest, and it refused
    // one whose script BaseCraft had renamed: issue 2.) Then it is
    // recomputed by BaseCraft's own [`catalog_digest`].
    if changed {
        sign(&mut entries);
    }
    write::sort(&mut entries);
    write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// Puts key 8 in `entries`, whose list of scripts changed.
fn sign(entries: &mut Vec<Entry>) {
    entries.retain(|e| {
        !(ipath(e).as_deref() == Some(&[17, 1]) && entry_kv(e).is_some_and(|(k, _)| k == 8))
    });
    if let Some(d) = catalog_digest(entries) {
        entries.push(kv_entry(&[17, 1], 8, d.to_vec()));
    }
}

/// `file` with `[17].[1]` key 8 as its list of scripts gives it
/// ([`catalog_digest`]): what `fmstore` adds scripts to leaves the old one,
/// and FileMaker refuses the file.
pub fn resign(file: &File) -> Result<Vec<u8>, Error> {
    let mut entries = write::entries_to_rewrite(file)?;
    // The digest with one is not known; the list cannot have changed.
    if entries.iter().any(full_access) {
        return Ok(file.bytes().to_vec());
    }
    sign(&mut entries);
    write::sort(&mut entries);
    write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// Whether `e` is the full-access flag (`F1`, SCR-01 §2.1) of a script, in
/// its entry or in the header's copy.
fn full_access(e: &Entry) -> bool {
    matches!(ipath(e).as_deref(), Some([17, 5, _] | [17, 1, 7, _]))
        && entry_kv(e).is_some_and(|(k, v)| k == 241 && v.iter().any(|&b| b != 0))
}

/// `[17].[1]` key 8, the integrity digest FileMaker checks when it opens
/// the file (it refuses a mismatch as "access privileges damaged"): MD5
/// over the catalog members `[17].[1].[7].[S]` in id order (folders and
/// separators included), each fed 8 zero bytes then its name in UTF-16BE,
/// nothing else. `None` for an empty catalog, which has no key 8.
/// ponytail: the 8 bytes are "private flags" in the public description,
/// zero for a member without the full-access flag. How a member with it is
/// fed is not known: [`save_scripts`] never gets here with one.
pub fn catalog_digest(entries: &[Entry]) -> Option<[u8; 16]> {
    // id → inline name; (id, key) → chunks of a long name.
    let mut names: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut long: BTreeMap<(u32, u32), Vec<u8>> = BTreeMap::new();
    for e in entries {
        let Some(p) = ipath(e) else { continue };
        if p.len() < 4 || p[..3] != [17, 1, 7] {
            continue;
        }
        let n = names.entry(p[3]).or_default();
        match (p.len(), entry_kv(e)) {
            (4, Some((16, v))) => *n = v,
            (5, Some((k, v))) if p[4] == 16 && k >= 1 => {
                long.insert((p[3], k), v);
            }
            _ => {}
        }
    }
    if names.is_empty() {
        return None;
    }
    let mut h = Vec::new();
    for (id, inline) in names {
        let chunks: Vec<u8> = long
            .range((id, 1)..=(id, u32::MAX))
            .flat_map(|(_, c)| c.iter().copied())
            .collect();
        let b = if chunks.is_empty() { inline } else { chunks };
        h.extend([0u8; 8]);
        for u in crate::text(&b).encode_utf16() {
            h.extend(u.to_be_bytes());
        }
    }
    Some(fmstore::containers::md5(&h))
}

/// New name in the catalog, the script node and the name index.
fn rename(entries: &mut Vec<Entry>, add: &mut Vec<Entry>, s: &Script) {
    let idv = id_ref(s.id);
    let bases: [&[u32]; 2] = [&[17, 1, 7, s.id], &[17, 5, s.id]];
    for base in bases {
        let mut long = base.to_vec();
        long.push(16);
        entries.retain(|e| {
            let p = ipath(e);
            let inline = p.as_deref() == Some(base) && entry_kv(e).is_some_and(|(k, _)| k == 16);
            !(inline || p.as_deref().is_some_and(|p| p.starts_with(&long)))
        });
        add.extend(value_entries(&spelled(base), 16, &s.name));
    }
    for e in entries.iter_mut() {
        let p = ipath(e);
        // The name index key of SCH-01 §2.3, as fmstore makes it.
        if p.as_deref() == Some(&[17, 1, 1]) && entry_kvl(e).is_some_and(|(_, v)| v == idv) {
            let k = fmstore::tables::collation_key(&s.name).0;
            *e = kvl(&[17, 1, 1], k, idv.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripts::SortOrder;

    /// FND-04 v1.2 §2.9.1: a value-list key is written with direction
    /// `02`, its reverse with `01`, and both read back.
    #[test]
    fn value_list_sort_directions() {
        let keys = [SortOrder::Custom(2), SortOrder::CustomReversed(2)]
            .map(|o| crate::graph::SortKey::new(130, 4, o));
        let b = crate::graph::sort_bytes(&keys);
        let entry = |dir: u8| [2, 1, 2, dir, 0, 0, 0, 0];
        assert!(b.windows(8).any(|w| w == entry(2)));
        assert!(b.ends_with(&entry(1)));
        assert_eq!(crate::scripts::sort_spec(&b), keys);
    }

    /// SCR-02 v1.3.1 §2.6.1, D23: its two records of Go to Record [First].
    /// A breakpoint is byte 25 bit `10`, not an option; an edit of another
    /// step or a copy of the script keeps it.
    #[test]
    fn breakpoints_are_stored_in_the_record() {
        let hex = |s: &str| -> Vec<u8> {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect()
        };
        let plain = hex("02010200000000000000000000000000000000000010000100000082");
        let marked = hex("02010200000000000000000000000000000000000010000100100082");
        let blank = File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
        let first = crate::scripts::step_from(plain.clone(), RawParams::default());
        let save = |f: &File, s: Vec<Script>| {
            let b = save_scripts(f, &s).unwrap();
            let f = File::from_bytes(b).unwrap();
            let s = crate::scripts::scripts(&f).unwrap();
            (f, s)
        };
        let script = Script {
            id: 1,
            name: "TT".into(),
            options: 0,
            steps: vec![Step::new(id::BEEP), first],
        };
        let (f, mut s) = save(&blank, vec![script]);
        assert_eq!(s[0].steps[1].raw[4..], plain[4..]);
        s[0].steps[1].breakpoint = true;
        let (f, mut s) = save(&f, s);
        let st = &s[0].steps[1];
        assert_eq!(st.raw, marked);
        assert_eq!((st.breakpoint, st.options, st.arg), (true, 0x82, 1));
        // Nothing edited: the same bytes. Another step edited: kept.
        assert_eq!(save_scripts(&f, &s).unwrap(), f.bytes());
        s[0].steps[0].enabled = false;
        s[0].steps.insert(0, Step::new(id::BEEP));
        // A copy of the script has it too.
        let mut copy = s[0].clone();
        (copy.id, copy.name) = (2, "TT Copy".into());
        s.push(copy);
        let (f, mut s) = save(&f, s);
        for s in &s {
            let on: Vec<bool> = s.steps.iter().map(|s| s.breakpoint).collect();
            assert_eq!(on, [false, false, true], "{}", s.name);
            assert_eq!(s.steps[2].raw, marked);
        }
        // `fmstore` reads and writes it apart from the parameter.
        let r = fmstore::scripts::decode_steps(&marked).unwrap();
        assert_eq!((r[0].breakpoint, r[0].param, r[0].param2), (true, 1, 0));
        assert_eq!(fmstore::scripts::encode_step(&r[0]).unwrap()[..], marked);
        s[0].steps[2].breakpoint = false;
        let (_, s) = save(&f, s);
        assert_eq!(s[0].steps[2].raw, plain);
        assert!(s[1].steps[2].breakpoint);
    }

    /// `[6].[5]` is the set of the requests' numbers, whatever was there.
    #[test]
    fn stored_requests_are_numbered() {
        let mut s = Step::new(id::PERFORM_FIND);
        for (n, want) in [
            (2, vec![(0, vec![0, 0, 0, 6])]),
            (1, vec![(1, vec![])]),
            (3, vec![(0, vec![0, 0, 0, 14])]),
            (0, vec![]),
        ] {
            s.params = StepParams::Find {
                pause: false,
                restore: true,
                requests: vec![
                    crate::scripts::FindRequest {
                        omit: true,
                        ..Default::default()
                    };
                    n
                ],
            };
            s.sync();
            let at = s.raw_params.kv.iter().filter(|((p, _), _)| *p == [6, 5]);
            let got: Vec<_> = at.map(|((_, k), v)| (*k, v.clone())).collect();
            assert_eq!(got, want, "{n}");
        }
    }

    /// FileMaker 26 ignores a stored sort order and refuses stored finds
    /// (400) without bit `0x8000`; its own steps carry both bits.
    #[test]
    fn stored_orders_and_requests_carry_both_bits() {
        let sort = StepParams::Sort {
            dialog: false,
            restore: true,
            keys: vec![(FieldRef::default(), SortOrder::Ascending).into()],
        };
        let find = StepParams::Find {
            pause: false,
            restore: true,
            requests: vec![Default::default()],
        };
        for (step, params, want) in [
            (id::SORT, sort, 0x200_8080u32),
            (id::PERFORM_FIND, find, 0x200_8000),
        ] {
            let mut s = Step::new(step);
            s.params = params;
            s.sync();
            assert_eq!(s.raw[24..28], want.to_be_bytes());
        }
        // Constrain and Extend Found Set, whose bits the workspace sets.
        for step in [126, 127] {
            let mut s = Step::new(step);
            s.options = opt::RESTORE;
            s.sync();
            assert_eq!(s.raw[24..28], 0x200_8000u32.to_be_bytes());
        }
        let mut s = Step::new(id::PERFORM_FIND);
        s.sync();
        assert_eq!(s.raw[24..28], [0; 4]);
    }
}
