//! Script steps of `template.xml` (IO-07 annex A): what
//! `crate::xmlcopy`'s `params` writes, read back.

use super::install::{Installer, elements, find, id_of, kid, kids, num};
use crate::clipboard::CalcSite;
use crate::scripts::{
    self, Calc, CustomDialog, DialogButton, DialogInput, HAS_CALC, InputTarget, ObjRef, Step,
    StoredRequest, TARGET_PART,
};
use crate::xmlcopy::{NO_PARAMETERS, step_name};
use crate::xmlimport::Element;

/// The steps that decide which others run (If, Else If, Loop, Exit Loop If,
/// Exit Script, the transaction steps) and those that decide which record,
/// field or window the next ones act on (Go to…, finds, New and Select
/// Window): without one of these the rest would write in another place.
const CONTROL: [u16; 21] = [
    68, 125, 71, 72, 103, 205, 206, 207, 6, 16, 17, 22, 28, 74, 99, 122, 123, 126, 127, 145, 228,
];
/// The steps IO-07 writes without `ParameterValues` when they say nothing.
const MAY_BE_BARE: [u16; 16] = [
    28, 30, 31, 72, 76, 81, 103, 116, 120, 127, 148, 150, 157, 195, 196, 208,
];

/// A `FieldReference` or `Variable` of a step.
struct Target {
    reference: ObjRef,
    /// A variable's name.
    name: Option<String>,
    rep: u16,
    /// A repetition that is a formula.
    rep_calc: Option<Calc>,
}

impl Installer<'_> {
    /// The steps of `list` of a known kind. One that lost something is
    /// turned off; where it decides what runs, all are.
    pub(super) fn read_steps(&mut self, list: &[&Element]) -> Vec<Step> {
        let mut out = vec![];
        let mut stop = false;
        for (n, e) in (1..).zip(list) {
            let code = num::<u16>(e, "id").unwrap_or(0);
            let Some(name) = step_name(code) else {
                let given = e.attr("name").or(e.attr("id")).unwrap_or_default();
                self.skip(format!("{n}: {given}: unknown step"));
                stop = true;
                continue;
            };
            let what = format!("{n}: {name}");
            let from = self.p.out.skipped.len();
            let mut step = self.step(e, code, &what);
            if self.p.out.skipped.len() > from {
                stop |= step.enabled && CONTROL.contains(&code);
                if step.enabled {
                    self.skip(format!("{what}: turned off"));
                }
                step.enabled = false;
            }
            out.push(step);
        }
        if stop {
            self.skip("all its steps are turned off".into());
            out.iter_mut().for_each(|s| s.enabled = false);
        }
        out
    }

    fn step(&mut self, e: &Element, code: u16, what: &str) -> Step {
        // Bytes 24 to 27.
        let options = kid(e, "Options").and_then(|o| o.text().trim().parse::<u32>().ok());
        let options = options.unwrap_or(0);
        let mut s = Step {
            code,
            enabled: e.attr("enable") != Some("False"),
            // Byte 25 bit `10` is a breakpoint.
            param2: (options >> 16) as u16 & !0x10,
            flags: options as u16,
            ..Step::default()
        };
        let mut dialog = CustomDialog::default();
        let params = kid(e, "ParameterValues");
        for p in params.into_iter().flat_map(|l| kids(l, "Parameter")) {
            let ty = p.attr("type").unwrap_or_default();
            let whole = match code {
                scripts::SHOW_CUSTOM_DIALOG => self
                    .dialog_part(&mut s, &mut dialog, p, ty, what)
                    .unwrap_or_else(|| self.param(&mut s, p, ty, what)),
                _ => self.param(&mut s, p, ty, what),
            };
            if !whole {
                self.skip(format!("{what}: {ty}"));
            }
        }
        if code == scripts::SHOW_CUSTOM_DIALOG {
            s = show_dialog(s, dialog);
        }
        let calc = s.parts.values().any(|p| p.calc.is_some());
        // The flag alone: a formula the package does not have.
        let empty = s.flags & HAS_CALC != 0 && !calc && code != scripts::SHOW_CUSTOM_DIALOG;
        let silent = params.is_none()
            && options != 0
            && !NO_PARAMETERS.contains(&code)
            && !MAY_BE_BARE.contains(&code);
        if empty || silent {
            self.skip(format!("{what}: its options"));
        }
        s
    }

    fn formula(&mut self, text: &str, what: &str) -> Option<Calc> {
        if text.trim().is_empty() {
            self.skip(format!("{what}: an empty formula"));
            return None;
        }
        self.p.compile(text, CalcSite::Step, what)
    }

    /// Every `Calculation` with a `position` under `e`, as the step's part
    /// of that number; `found` when `e` has one.
    fn calcs(&mut self, s: &mut Step, e: &Element, what: &str) -> bool {
        let mut found = false;
        for c in elements(e) {
            let text = kid(c, "Calculation").and_then(|c| kid(c, "Text"));
            match (c.name.as_str(), num::<u16>(c, "position"), text) {
                ("Calculation", Some(n), Some(t)) => {
                    found = true;
                    if let Some(calc) = self.formula(&t.text(), what) {
                        s.parts.entry(n).or_default().calc = Some(calc);
                    }
                }
                // Read by `layout_container` and `target`.
                ("LayoutReferenceContainer" | "FieldReference" | "Variable", ..) => {}
                _ => found |= self.calcs(s, c, what),
            }
        }
        found
    }

    /// The field or variable in `p`; `None` when it has none known here.
    fn target(&mut self, p: &Element, what: &str) -> Option<Target> {
        let (e, reference, name) = match (kid(p, "FieldReference"), kid(p, "Variable")) {
            (Some(f), _) => (f, ObjRef::Field(self.map.field(f)?), None),
            (None, Some(v)) => {
                let name = v.attr("value").filter(|n| !n.is_empty())?;
                (v, ObjRef::Variable, Some(name.to_string()))
            }
            _ => return None,
        };
        let text = kid(e, "repetition").and_then(|r| find(r, "Text"));
        let text = text.map_or("1".into(), Element::text);
        let (mut rep, mut rep_calc) = (1, None);
        match text.trim().parse() {
            Ok(n) => rep = n,
            Err(_) => rep_calc = self.formula(&text, what),
        }
        Some(Target {
            reference,
            name,
            rep,
            rep_calc,
        })
    }

    /// The `LayoutReferenceContainer` in `p`.
    fn layout_container(&mut self, s: &mut Step, p: &Element, what: &str) -> bool {
        let Some(c) = kid(p, "LayoutReferenceContainer") else {
            return true;
        };
        s.param = num(c, "value").unwrap_or(0);
        match s.param {
            3 | 4 => {
                s.reference = Some(ObjRef::Object(0));
                self.calcs(s, c, what)
            }
            5 => {
                let id = id_of(kid(c, "LayoutReference"));
                s.reference = self.map.layouts.get(&id).map(|&i| ObjRef::Object(i));
                s.reference.is_some()
            }
            0 | 1 => true,
            _ => false,
        }
    }

    fn new_window(&mut self, s: &mut Step, p: &Element, what: &str) -> bool {
        let Some(w) = kid(p, "WindowReference") else {
            return false;
        };
        let style = kid(w, "Style").and_then(|e| num::<u32>(e, "value"));
        if let Some(v) = style.filter(|v| *v != crate::windows::UNSET) {
            s.parts.entry(0).or_default().k03 = Some(v.to_be_bytes().to_vec());
        }
        self.calcs(s, w, what);
        self.layout_container(s, w, what)
    }

    fn animation(s: &mut Step, p: &Element) {
        let v = kid(p, "Animation").and_then(|a| num::<u32>(a, "value"));
        if let Some(v) = v.filter(|v| *v != 0) {
            s.raw.insert(0x86, v.to_be_bytes().to_vec());
        }
    }

    fn requests(&self, p: &Element) -> Option<Vec<StoredRequest>> {
        let set = kid(p, "FindRequestSet")?;
        let one = |r: &Element| -> Option<StoredRequest> {
            let criteria = kids(r, "find").map(|c| {
                let field = self.map.field(kid(c, "FieldReference")?)?;
                Some((field, c.attr("criteria")?.to_string()))
            });
            Some(StoredRequest {
                // 🔸 BaseCraft leaves it empty for an omit request.
                omit: r.attr("action") != Some("find"),
                criteria: criteria.collect::<Option<_>>()?,
            })
        };
        kids(set, "FindRequest").map(one).collect()
    }

    /// Reads parameter `p` of type `ty` into `s`; false when it is not one
    /// this reader knows, or names what was not installed.
    fn param(&mut self, s: &mut Step, p: &Element, ty: &str, what: &str) -> bool {
        match ty {
            // In `Options`.
            "Boolean" | "Restore" => true,
            "Comment" | "Text" => {
                let text = kid(p, ty).and_then(|t| t.attr("value"));
                s.parts.entry(0).or_default().name = text.map(str::to_string);
                true
            }
            "FieldReference" | "Target" => {
                let Some(t) = self.target(p, what) else {
                    return false;
                };
                let at = if ty == "Target" { TARGET_PART } else { 10 };
                s.reference = Some(t.reference);
                s.repetition = t.rep;
                if t.name.is_some() || t.rep_calc.is_some() {
                    let part = s.parts.entry(at).or_default();
                    (part.name, part.calc) = (t.name, t.rep_calc);
                }
                true
            }
            "List" if [scripts::PERFORM_SCRIPT, 164].contains(&s.code) => {
                match kid(p, "List").and_then(|l| num::<u16>(l, "value")) {
                    Some(1) => match find(p, "ScriptReference") {
                        Some(r) => self.script(s, r),
                        // None was chosen.
                        None => true,
                    },
                    Some(2) => self.calcs(s, p, what),
                    _ => false,
                }
            }
            // « Always »: its option says it.
            "List" if s.code == scripts::LOOP => true,
            "List" | "Records" | "Portal" => {
                let value = kid(p, "List").and_then(|l| num(l, "value"));
                s.param = value.unwrap_or(0);
                if ty != "List" && s.param == 5 {
                    let found = self.calcs(s, p, what);
                    s.parts.entry(0).or_default().k03 = Some(vec![0xFF; 4]);
                    return found;
                }
                value.is_some()
            }
            "ScriptReference" => {
                self.calcs(s, p, what);
                kid(p, "ScriptReference").is_some_and(|r| self.script(s, r))
            }
            "LayoutReferenceContainer" => self.layout_container(s, p, what),
            "Animation" => {
                Self::animation(s, p);
                true
            }
            "Related" => {
                let t = kid(p, "TableOccurrenceReference");
                let occ = t.and_then(|t| self.map.occs.get(&id_of(Some(t))));
                s.parts.entry(0).or_default().table = occ.map(|o| o.0);
                let known = t.is_none() || occ.is_some();
                let layout = self.layout_container(s, p, what);
                if kid(p, "WindowReference").is_some() {
                    return known & layout & self.related_window(s, p, what);
                }
                Self::animation(s, p);
                known & layout
            }
            "Variable" => {
                self.calcs(s, p, what);
                let name = kid(p, "Name").and_then(|n| n.attr("value"));
                s.parts.entry(0).or_default().name = name.map(str::to_string);
                name.is_some()
            }
            // Pause: for a duration, else indefinitely.
            "Options" if s.code == 62 => {
                s.param = u16::from(self.calcs(s, p, what));
                true
            }
            "SortSpecification" => {
                let Some(e) = kid(p, "SortSpecification") else {
                    return false;
                };
                let (keys, whole) = self.sort(e);
                let on = |k: &str| e.attr(k) == Some("True");
                s.sort_options = u16::from(!on("maintain")) | u16::from(on("blanksLast")) << 1;
                s.sort = Some(keys);
                whole
            }
            "WindowReference" if s.code == 122 => self.new_window(s, p, what),
            "WindowReference" => {
                let select = find(p, "Select").and_then(|e| num(e, "kind"));
                s.param = select.unwrap_or(0);
                self.calcs(s, p, what);
                s.param <= 1
            }
            "FindRequest" => {
                s.requests = self.requests(p);
                s.requests.is_some()
            }
            // The file itself, or none.
            "DataSourceReference" => {
                kid(p, "DataSourceReference").is_some_and(|d| num::<u32>(d, "id") == Some(0))
            }
            "Export" | "ImportField" | "UniversalPathList" | "CustomMenuSet" | "Options" => false,
            // The formulas have names of their own; what holds something
            // else is not known.
            _ => self.calcs(s, p, what) || elements(p).next().is_none() || only_formulas(p),
        }
    }

    /// Go to Related Record's new window; its layout is the step's own.
    fn related_window(&mut self, s: &mut Step, p: &Element, what: &str) -> bool {
        let (param, reference) = (s.param, s.reference);
        let whole = self.new_window(s, p, what);
        (s.param, s.reference) = (param, reference);
        whole
    }

    fn script(&self, s: &mut Step, r: &Element) -> bool {
        let id = self.map.scripts.get(&id_of(Some(r)));
        s.reference = id.map(|&i| ObjRef::Object(i));
        id.is_some()
    }

    /// A button or an input field of Show Custom Dialog; `None` for its
    /// other parameters.
    fn dialog_part(
        &mut self,
        s: &mut Step,
        d: &mut CustomDialog,
        p: &Element,
        ty: &str,
        what: &str,
    ) -> Option<bool> {
        let of = |prefix: &str| {
            let n: usize = ty.strip_prefix(prefix)?.parse().ok()?;
            (1..=3).contains(&n).then(|| n - 1)
        };
        let on = |name: &str| {
            kids(p, "Boolean").any(|b| b.attr("type") == Some(name) && is_true(b.attr("value")))
        };
        if let Some(n) = of("Button") {
            let mut own = Step::default();
            self.calcs(&mut own, p, what);
            let b = DialogButton {
                text: p.attr("value").unwrap_or_default().into(),
                label: own.parts.into_values().find_map(|p| p.calc),
                commit: on("Commit"),
            };
            d.buttons[n] = Some(b).filter(|b| *b != DialogButton::default());
            return Some(true);
        }
        let n = of("Field")?;
        let inner = |t: &str| kids(p, "Parameter").find(|e| e.attr("type") == Some(t));
        let Some(t) = inner("Target").and_then(|t| self.target(t, what)) else {
            return Some(false);
        };
        let mut own = Step::default();
        if let Some(l) = inner("Label") {
            self.calcs(&mut own, l, what);
        }
        let target = match (t.reference, t.name) {
            (ObjRef::Field(f), _) => InputTarget::Field(f),
            (_, name) => InputTarget::Variable(name.unwrap_or_default()),
        };
        d.inputs[n] = Some(DialogInput {
            target,
            label: own.parts.into_values().find_map(|p| p.calc),
            password: on("Password"),
        });
        // Its repetition: [`show_dialog`] gives it to the step.
        let part = s.parts.entry(TARGET_PART + n as u16).or_default();
        part.calc = t.rep_calc;
        part.k10 = Some(t.rep.to_be_bytes().to_vec());
        Some(true)
    }
}

fn is_true(v: Option<&str>) -> bool {
    v == Some("True")
}

/// Whether `e` has nothing but empty places for formulas.
fn only_formulas(e: &Element) -> bool {
    elements(e).all(|c| {
        ["Name", "repetition", "value", "Parameter"].contains(&&*c.name) && only_formulas(c)
    })
}

/// The Show Custom Dialog step of `d`, with the options, title, message,
/// places and repetitions read into `s`.
fn show_dialog(s: Step, mut d: CustomDialog) -> Step {
    let calc = |n: u16| s.parts.get(&n).and_then(|p| p.calc.clone());
    (d.title, d.message) = (calc(0), calc(1));
    let mut out = scripts::show_custom_dialog(d);
    (out.enabled, out.param2, out.flags) = (s.enabled, s.param2, s.flags);
    for (n, p) in s.parts {
        if n < 2 {
            continue;
        }
        let Some(input) = n.checked_sub(TARGET_PART) else {
            out.parts.insert(n, p);
            continue;
        };
        if p.calc.is_some() {
            out.parts.entry(n).or_default().calc = p.calc;
        }
        let Some(rep) = p.k10 else { continue };
        if input == 0 {
            out.repetition = u16::from_be_bytes([rep[0], rep[1]]);
        } else if let Some(k10) = out.parts.get_mut(&input).and_then(|p| p.k10.as_mut())
            && let Some(at) = k10.get_mut(12..14)
        {
            at.copy_from_slice(&rep);
        }
    }
    out
}
