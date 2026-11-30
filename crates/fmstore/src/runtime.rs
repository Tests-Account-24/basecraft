//! SCR-02 v1.0 (part 1), SCR-03 v1.1, SCR-05 v1.0, SCR-10 v1.0, SCR-14
//! v1.0 and REC-07 v1.2: a script interpreter over the steps of SCR-01
//! v1.1.
//!
//! - [`Runtime`]: one file session. It owns the file, the global `$$`
//!   variables, `Get ( LastError )`, the error-capture flag, the
//!   transaction, the windows with their records and record locks, the
//!   alert and dialog logs and the call stack. [`Runtime::run`] performs a
//!   script.
//! - [`Calc`]: the caller's evaluator. The runtime never evaluates a
//!   formula; it hands [`crate::scripts::Calc`] parts to [`Calc::eval`]
//!   with itself, so the evaluator reads `Get ( ScriptParameter )`
//!   ([`Runtime::script_parameter`]), `Get ( ScriptResult )`,
//!   `Get ( ScriptName )`, `Get ( LastError )`,
//!   `Get ( TransactionOpenState )` and the `$` / `$$` variables
//!   ([`Runtime::variable`]). [`Calc::step`] runs the steps the runtime
//!   does not know (Enter Find Mode, Perform Find, …) through the public
//!   [`Runtime`] operations.
//!
//! Call stack (SCR-02): an explicit frame stack, no recursion, so 100 000
//! nested *Exécuter script* need no native stack. Each frame has its
//! parameter, its own `$` locals and the last sub-script result. `$$` live
//! in the session. *Fin de script* pops one frame and hands its result to
//! the caller; *Interrompre script* clears the stack.
//!
//! Control (SCR-10): the block steps jump by their stored parameters
//! ([`crate::scripts::link_branches`]): a false If / Else If goes to the
//! next Else If (tested in turn), Else or End If; an Else If or Else
//! reached after a branch ran goes past the End If; a true Exit Loop If
//! goes past its End Loop; End Loop goes back after its Loop.
//!
//! Transactions (REC-07 v1.2): one per session, so a sub-script sees the
//! caller's block (§2.7). An error that reverts it in a sub-script drops
//! the frames above the one that opened the block, which goes on after
//! its *Valider la transaction*. A block whose script ends (*Fin de
//! script*, *Interrompre script*, or the last step) while open is
//! reverted. Revert on error is on at the start of every script, and the
//! caller's setting comes back when a sub-script returns.
//!
//! Errors (SCR-03): every step sets `Get ( LastError )`, 0 on success,
//! except the control steps. *Exécuter script* sets 0 and the sub-script's
//! steps then set it, so the caller reads the sub-script's last error. One
//! error-capture flag for the whole stack, off at every launch (v1.1). With
//! capture off, an error other than 101 is logged as an [`Alert`]
//! (answered *Continuer*).
//!
//! Choices, each 🔸 or silent in the specs:
//! - If / Else If / Else / End If / Loop / Exit Loop If / End Loop leave
//!   `Get ( LastError )` unchanged (only If was observed); a disabled step
//!   is skipped and leaves it too; a step the runtime and [`Calc::step`]
//!   do not know also leaves it;
//! - an If / Else If / Exit Loop If whose condition fails to evaluate is
//!   false;
//! - Pause/Resume Script and Install OnTimer Script do nothing (error 0);
//!   Allow User Abort only sets [`Runtime::user_abort`] (on at launch);
//! - a script that ends without *Fin de script* gives an empty result;
//! - a calculation error in a step is that step's error (the step does
//!   nothing else); *Fin de script* then returns an empty result;
//! - *Ouvrir une transaction* while a block is open (only possible across
//!   scripts) keeps the first block;
//! - an alert is logged for every error but 101 when capture is off; only
//!   400 and 401 have a known text;
//! - *Définir rubrique* / *Insérer résultat du calcul*: the field must
//!   belong to the current window's table (no related records), else
//!   [`FIELD_MISSING`]; calculation and summary fields give 201; a range
//!   validation is checked when it is « always » without override,
//!   numerically (`,` or `.`), an empty value passing; uniqueness likewise
//!   at *Valider enreg./requêtes*, by exact text against the table's other
//!   records, whatever its « skip validation » option;
//! - *Définir rubrique par nom*: `occurrence::field` (or a bare field of
//!   the current table), names compared without case;
//! - moving to another record (*Afficher enreg/requête/page*, *Nouvel*
//!   / *Dupliquer enreg./requête*) commits the open one first; its error
//!   is the step's;
//! - *Supprimer enreg./requête* goes to the record at the same position,
//!   or the new last one; its dialog, when asked, is logged in
//!   [`Runtime::dialogs`] and answered *Supprimer*;
//! - the windows are a stack: a new window is in front, closing the front
//!   one drops its uncommitted values and its locks.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use cal01::Value;
use fmfind::FindError;

use crate::fields::{Field, Kind as FieldKind, read_fields};
use crate::occurrences::read_occurrences;
use crate::record::{Record, read_record};
use crate::records::{
    AutoContext, Browse, FieldInfo, RecordError, WriteWith, record_ids, record_path,
    set_next_serial_value,
};
use crate::scripts::{
    self, ALLOW_USER_ABORT, CLOSE_WINDOW, COMMIT_RECORDS, COMMIT_TRANSACTION, DELETE_RECORD,
    DUPLICATE_RECORD, ELSE, ELSE_IF, END_IF, END_LOOP, EXIT_LOOP_IF, EXIT_SCRIPT, GO_TO_LAYOUT,
    GO_TO_RECORD, HALT_SCRIPT, IF, INSERT_CALC_RESULT, INSTALL_ONTIMER, LOOP, NEW_RECORD,
    NEW_WINDOW, NO_DIALOG, OPEN_RECORD, OPEN_TRANSACTION, ObjRef, PAUSE, PERFORM_SCRIPT,
    REVERT_RECORD, REVERT_TRANSACTION, SET_ERROR_CAPTURE, SET_FIELD, SET_FIELD_BY_NAME,
    SET_NEXT_SERIAL, SET_REVERT_ON_ERROR, SET_VARIABLE, ScriptError, Step, is_on,
};
pub use crate::scripts::{
    commit_transaction, open_transaction, revert_transaction, set_revert_on_error,
};
pub use crate::transactions::{FIELD_NOT_MODIFIABLE, RECORD_LOCKED, RECORD_MISSING};
use crate::transactions::{Flow, Locks, Transaction};
use crate::update::Layout;

/// *Exécuter script* with an unknown script (SCR-05 E01).
pub const SCRIPT_MISSING: u16 = 104;
/// *Exécuter la recherche* with an empty request (SCR-05 E02).
pub const EMPTY_REQUEST: u16 = 400;
/// *Exécuter la recherche* that matches no record (SCR-05 E02).
pub const NO_RECORDS: u16 = 401;
/// *Définir rubrique* outside a range validated « always » (SCR-05 E01).
pub const OUT_OF_RANGE: u16 = 503;
/// *Valider enreg./requêtes* with a duplicate in a field validated
/// « always » unique (SCR-05 E01).
pub const NOT_UNIQUE: u16 = 504;
/// 🔸 Not observed: a step naming a field that is not in the current
/// table (CAL's « field missing » code).
pub const FIELD_MISSING: u16 = 102;

/// The dialog of *Supprimer enreg./requête* with dialog (SCR-14 §2.2),
/// answered *Supprimer*.
pub const DELETE_DIALOG: &str =
    "Souhaitez-vous supprimer définitivement la TOTALITE de cet enregistrement ?";

/// The caller's evaluator (fmformula / cal01 at a higher layer).
pub trait Calc {
    /// Evaluates `f` in the current context; `Err(code)` is the step's
    /// error.
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16>;
    /// `GetAsText`, for *Définir rubrique*, *Afficher enreg/requête/page*
    /// and *Définir valeur en série suiv.*.
    fn text(&self, v: &Value) -> String;
    /// The value as an If test.
    fn truth(&self, v: &Value) -> bool;
    /// A step the runtime does not run itself: `Some(error)` when known.
    fn step(&mut self, _step: &Step, _rt: &mut Runtime) -> Result<Option<u16>, RecordError> {
        Ok(None)
    }
}

/// An alert shown because error capture was off (SCR-03 §2.3), answered
/// *Continuer*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// The script whose step failed.
    pub script: u32,
    pub code: u16,
    /// The text, when observed.
    pub text: Option<String>,
}

/// The alert text of `code`, when known (FND-01 §2.8, SCR-03 §2.3).
pub fn alert_text(code: u16) -> Option<String> {
    match code {
        NO_RECORDS => Some(FindError::NoRecords.to_string()),
        EMPTY_REQUEST => Some(FindError::EmptyRequest.to_string()),
        _ => None,
    }
}

/// A window: its record (and table) and its layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    /// The current record; id 0 when the table has none.
    pub record: Browse,
    /// *Activer modèle*: the layout id only.
    pub layout: Option<u32>,
}

type Vars = HashMap<(String, i64), Value>;

struct Frame {
    script: u32,
    name: Rc<str>,
    steps: Rc<[Step]>,
    pc: usize,
    param: Value,
    result: Value,
    locals: Vars,
    /// The caller's revert on error, back when this frame goes.
    caller_revert_on_error: bool,
}

const NO_AUTO: AutoContext<'static> = AutoContext {
    user: "",
    account: "",
    date: "",
    time: "",
    timestamp: "",
};

/// One file session.
pub struct Runtime {
    pub file: Vec<u8>,
    /// How the file is written.
    pub storage: Layout,
    scripts: BTreeMap<u32, (Rc<str>, Rc<[Step]>)>,
    globals: Vars,
    last_error: u16,
    capture: bool,
    /// Alerts shown so far, oldest first.
    pub alerts: Vec<Alert>,
    /// Front window last; never empty.
    windows: Vec<Window>,
    pub locks: Locks,
    frames: Vec<Frame>,
    tx: Transaction,
    /// The stack depth of the frame that opened the block.
    tx_owner: usize,
    user_abort: bool,
    /// Dialogs shown so far (answered with their default), oldest first.
    pub dialogs: Vec<String>,
}

fn key(name: &str, rep: i64) -> (String, i64) {
    (name.to_lowercase(), rep)
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok()
}

impl Runtime {
    /// The scripts of `file` and one window on the first record of
    /// `table`.
    pub fn new(file: Vec<u8>, storage: Layout, table: u32) -> Result<Self, ScriptError> {
        let scripts = scripts::read_scripts(&file)?
            .into_values()
            .filter(|s| s.kind() == scripts::Kind::Script)
            .map(|s| (s.id, (Rc::from(s.name), Rc::from(s.steps))))
            .collect();
        let first = record_ids(&file, table)
            .map_err(|_| ScriptError::Malformed("table"))?
            .first()
            .copied()
            .unwrap_or(0);
        Ok(Self {
            file,
            storage,
            scripts,
            globals: Vars::new(),
            last_error: 0,
            capture: false,
            alerts: vec![],
            windows: vec![Window {
                id: 1,
                record: Browse::go(table, first),
                layout: None,
            }],
            locks: Locks::default(),
            frames: vec![],
            tx: Transaction::new(),
            tx_owner: 0,
            user_abort: true,
            dialogs: vec![],
        })
    }

    // ---- what calculations read ----

    /// `Get ( ScriptParameter )`; empty outside a script.
    pub fn script_parameter(&self) -> Value {
        self.frames
            .last()
            .map_or_else(Value::empty, |f| f.param.clone())
    }
    /// `Get ( ScriptResult )`: the last sub-script's result.
    pub fn script_result(&self) -> Value {
        self.frames
            .last()
            .map_or_else(Value::empty, |f| f.result.clone())
    }
    /// `Get ( ScriptName )`.
    pub fn script_name(&self) -> String {
        self.frames
            .last()
            .map_or_else(String::new, |f| f.name.to_string())
    }
    /// `Get ( LastError )`.
    pub fn last_error(&self) -> u16 {
        self.last_error
    }
    /// `Get ( TransactionOpenState )`.
    pub fn transaction_open_state(&self) -> u8 {
        self.tx.open_state()
    }
    pub fn error_capture(&self) -> bool {
        self.capture
    }
    /// *Autoriser l'annulation par l'utilisateur*.
    pub fn user_abort(&self) -> bool {
        self.user_abort
    }
    /// The call stack depth.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }
    /// A `$$` (session) or `$` (current script) variable; empty when unset.
    pub fn variable(&self, name: &str, rep: i64) -> Value {
        let vars = if name.starts_with("$$") {
            Some(&self.globals)
        } else {
            self.frames.last().map(|f| &f.locals)
        };
        vars.and_then(|v| v.get(&key(name, rep)).cloned())
            .unwrap_or_else(Value::empty)
    }
    /// Sets a variable; a `$` outside a script is dropped.
    pub fn set_variable(&mut self, name: &str, rep: i64, v: Value) {
        let vars = if name.starts_with("$$") {
            Some(&mut self.globals)
        } else {
            self.frames.last_mut().map(|f| &mut f.locals)
        };
        if let Some(vars) = vars {
            vars.insert(key(name, rep), v);
        }
    }
    /// The front window.
    pub fn window(&self) -> &Window {
        &self.windows[self.windows.len() - 1]
    }
    /// Every window, front last.
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }
    fn front(&mut self) -> &mut Window {
        let n = self.windows.len() - 1;
        &mut self.windows[n]
    }

    // ---- running ----

    /// Performs script `id` with `param` until the stack is empty.
    /// Storage failures abort the run.
    pub fn run(&mut self, id: u32, param: Value, calc: &mut dyn Calc) -> Result<(), RecordError> {
        self.capture = false;
        self.user_abort = true;
        self.last_error = 0;
        self.tx = Transaction::new();
        if !self.push(id, param) {
            self.last_error = SCRIPT_MISSING;
            return Ok(());
        }
        while let Some(f) = self.frames.last_mut() {
            let steps = Rc::clone(&f.steps);
            let Some(step) = steps.get(f.pc) else {
                self.ret(Value::empty())?;
                continue;
            };
            f.pc += 1;
            if !step.enabled {
                continue;
            }
            if let Some(code) = self.exec(step, calc)? {
                self.finish(code)?;
            }
        }
        Ok(())
    }

    fn push(&mut self, id: u32, param: Value) -> bool {
        let Some((name, steps)) = self.scripts.get(&id) else {
            return false;
        };
        self.frames.push(Frame {
            script: id,
            name: Rc::clone(name),
            steps: Rc::clone(steps),
            pc: 0,
            param,
            result: Value::empty(),
            locals: Vars::new(),
            caller_revert_on_error: self.tx.revert_on_error(),
        });
        self.tx.set_revert_on_error(true);
        true
    }

    /// Pops frames down to `depth`; a block whose script went is reverted.
    fn pop_to(&mut self, depth: usize) -> Result<(), RecordError> {
        while self.frames.len() > depth {
            if let Some(f) = self.frames.pop() {
                self.tx.set_revert_on_error(f.caller_revert_on_error);
            }
        }
        if self.tx.open_state() == 1 && self.tx_owner > depth {
            self.release();
            self.with_tx(|tx, f, b, l| tx.revert(f, b, l))?;
            self.settle()?;
        }
        Ok(())
    }

    fn ret(&mut self, result: Value) -> Result<(), RecordError> {
        self.pop_to(self.frames.len().saturating_sub(1))?;
        if let Some(caller) = self.frames.last_mut() {
            caller.result = result;
        }
        Ok(())
    }

    /// After a step: `Get ( LastError )`, the alert, revert on error.
    fn finish(&mut self, code: u16) -> Result<(), RecordError> {
        self.last_error = code;
        if code != 0 && code != RECORD_MISSING && !self.capture {
            self.alerts.push(Alert {
                script: self.frames.last().map_or(0, |f| f.script),
                code,
                text: alert_text(code),
            });
        }
        let flow = self.with_tx(|tx, f, b, l| tx.error(code, f, b, l))?;
        self.after(flow)
    }

    fn with_tx<R>(
        &mut self,
        op: impl FnOnce(&mut Transaction, &mut Vec<u8>, &mut Browse, Layout) -> Result<R, RecordError>,
    ) -> Result<R, RecordError> {
        let n = self.windows.len() - 1;
        op(
            &mut self.tx,
            &mut self.file,
            &mut self.windows[n].record,
            self.storage,
        )
    }

    /// After a revert: the lock goes, records that went are left, the
    /// sub-scripts above the block's script go, and that script goes on
    /// after the matching *Valider la transaction* (which may be the
    /// failing step itself).
    fn after(&mut self, flow: Flow) -> Result<(), RecordError> {
        if flow == Flow::Continue {
            return Ok(());
        }
        self.release();
        self.settle()?;
        self.pop_to(self.tx_owner)?;
        if let Some(f) = self.frames.last_mut() {
            let from = f.pc.saturating_sub(1);
            f.pc = f.steps[from..]
                .iter()
                .position(|s| s.enabled && s.code == COMMIT_TRANSACTION)
                .map_or(f.steps.len(), |i| from + i + 1);
        }
        Ok(())
    }

    fn eval(&mut self, step: &Step, part: u16, calc: &mut dyn Calc) -> Option<Result<Value, u16>> {
        let f = step.parts.get(&part)?.calc.as_ref()?;
        Some(calc.eval(f, self))
    }

    /// Goes on after step `pos`.
    fn jump(&mut self, pos: u16) {
        if let Some(f) = self.frames.last_mut() {
            f.pc = usize::from(pos) + 1;
        }
    }

    /// A condition in part `0000`; an error is false.
    fn test(&mut self, step: &Step, calc: &mut dyn Calc) -> bool {
        matches!(self.eval(step, 0, calc), Some(Ok(v)) if calc.truth(&v))
    }

    fn steps(&self) -> Rc<[Step]> {
        self.frames
            .last()
            .map_or_else(|| Rc::from(vec![]), |f| Rc::clone(&f.steps))
    }

    /// A false If / Else If whose target is `pos`: the Else Ifs from `pos`
    /// are tested in turn; the first true one runs, else the Else or End If.
    fn branch(&mut self, mut pos: u16, calc: &mut dyn Calc) {
        let steps = self.steps();
        for _ in 0..steps.len() {
            match steps.get(usize::from(pos)) {
                Some(s) if s.code == ELSE_IF && s.enabled => {
                    if self.test(s, calc) {
                        break;
                    }
                    pos = s.param;
                }
                _ => break,
            }
        }
        self.jump(pos);
    }

    /// A branch ran: past the End If, following the Else If / Else chain
    /// from `pos`.
    fn past_end_if(&mut self, mut pos: u16) {
        let steps = self.steps();
        for _ in 0..steps.len() {
            match steps.get(usize::from(pos)) {
                Some(s) if matches!(s.code, ELSE_IF | ELSE) => pos = s.param,
                _ => break,
            }
        }
        self.jump(pos);
    }

    /// One step: `Some(error)`, or `None` when `Get ( LastError )` stays.
    fn exec(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<Option<u16>, RecordError> {
        let code = match step.code {
            IF => {
                if !self.test(step, calc) {
                    self.branch(step.param, calc);
                }
                return Ok(None);
            }
            ELSE_IF | ELSE => {
                self.past_end_if(step.param);
                return Ok(None);
            }
            EXIT_LOOP_IF => {
                if self.test(step, calc) {
                    self.jump(step.param);
                }
                return Ok(None);
            }
            END_LOOP => {
                self.jump(step.param);
                return Ok(None);
            }
            END_IF | LOOP => return Ok(None),
            PAUSE | INSTALL_ONTIMER => 0,
            ALLOW_USER_ABORT => {
                self.user_abort = is_on(step);
                0
            }
            SET_VARIABLE => self.set_var(step, calc),
            SET_FIELD => self.set_field(step, calc)?,
            SET_NEXT_SERIAL => self.set_next_serial(step, calc)?,
            GO_TO_RECORD => self.go_to_record(step, calc)?,
            COMMIT_RECORDS => self.commit_records()?,
            NEW_RECORD => self.new_record()?,
            DUPLICATE_RECORD => self.duplicate_record()?,
            DELETE_RECORD => {
                if step.flags & NO_DIALOG == 0 {
                    self.dialogs.push(DELETE_DIALOG.into());
                }
                self.delete_record()?
            }
            OPEN_RECORD => self.open_record()?,
            REVERT_RECORD => self.revert_record()?,
            SET_FIELD_BY_NAME => self.set_field_by_name(step, calc)?,
            INSERT_CALC_RESULT => self.set_field(step, calc)?,
            NEW_WINDOW => self.new_window(),
            CLOSE_WINDOW => self.close_window(),
            PERFORM_SCRIPT => {
                let param = match self.eval(step, 0, calc) {
                    Some(Err(c)) => return Ok(Some(c)),
                    Some(Ok(v)) => v,
                    None => Value::empty(),
                };
                match step.reference {
                    Some(ObjRef::Object(id)) if self.push(id, param) => 0,
                    _ => SCRIPT_MISSING,
                }
            }
            EXIT_SCRIPT => {
                let (result, code) = match self.eval(step, 0, calc) {
                    Some(Ok(v)) => (v, 0),
                    Some(Err(c)) => (Value::empty(), c),
                    None => (Value::empty(), 0),
                };
                self.ret(result)?;
                code
            }
            HALT_SCRIPT => {
                self.pop_to(0)?;
                0
            }
            GO_TO_LAYOUT => {
                if let Some(ObjRef::Object(id)) = step.reference {
                    self.front().layout = Some(id);
                }
                0
            }
            SET_ERROR_CAPTURE => {
                self.capture = is_on(step);
                0
            }
            OPEN_TRANSACTION => {
                if self.tx.open_state() == 0 {
                    self.tx_owner = self.frames.len();
                }
                self.tx.open();
                0
            }
            COMMIT_TRANSACTION => match self.unique_violation()? {
                Some(c) => c,
                None => {
                    self.with_tx(|tx, f, b, l| tx.commit(f, b, l))?;
                    self.release();
                    0
                }
            },
            REVERT_TRANSACTION => {
                let flow = self.with_tx(|tx, f, b, l| tx.revert(f, b, l))?;
                self.after(flow)?;
                0
            }
            SET_REVERT_ON_ERROR => {
                self.tx.set_revert_on_error(is_on(step));
                0
            }
            _ => return calc.step(step, self),
        };
        Ok(Some(code))
    }

    fn set_var(&mut self, step: &Step, calc: &mut dyn Calc) -> u16 {
        let Some(name) = step.parts.get(&0).and_then(|p| p.name.clone()) else {
            return 0;
        };
        let v = match self.eval(step, 1, calc) {
            Some(Ok(v)) => v,
            Some(Err(c)) => return c,
            None => Value::empty(),
        };
        let rep = match self.eval(step, 2, calc) {
            Some(Ok(r)) => number(&calc.text(&r)).map_or(1, |n| n as i64),
            Some(Err(c)) => return c,
            None => 1,
        };
        self.set_variable(&name, rep, v);
        0
    }

    /// The step's field when it is in the front window's table.
    fn field_of(&self, step: &Step) -> Result<Option<(u32, Field)>, RecordError> {
        let Some(ObjRef::Field(fr)) = step.reference else {
            return Ok(None);
        };
        let table = self.window().record.table;
        let occ = read_occurrences(&self.file)?;
        if occ
            .get(&fr.occurrence)
            .and_then(|o| o.def.as_ref())
            .map(|d| d.table)
            != Some(table)
        {
            return Ok(None);
        }
        Ok(read_fields(&self.file, table)?
            .fields
            .remove(&fr.field)
            .map(|f| (fr.field, f)))
    }

    fn has_record(&self) -> Result<bool, RecordError> {
        let b = &self.window().record;
        Ok(record_ids(&self.file, b.table)?.contains(&b.id))
    }

    /// The field named `occurrence::field` (or a bare field name) in the
    /// front window's table.
    fn field_named(&self, name: &str) -> Result<Option<(u32, Field)>, RecordError> {
        let table = self.window().record.table;
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let field = match name.split_once("::") {
            Some((occ, field)) => {
                let here = read_occurrences(&self.file)?
                    .values()
                    .any(|o| same(&o.name, occ) && o.def.as_ref().map(|d| d.table) == Some(table));
                if !here {
                    return Ok(None);
                }
                field
            }
            None => name,
        };
        Ok(read_fields(&self.file, table)?
            .fields
            .into_iter()
            .find(|(_, f)| same(&f.name, field)))
    }

    /// *Définir rubrique par nom* (SCR-14 W08): an unknown name is 102.
    fn set_field_by_name(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let name = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let target = self.field_named(&name)?;
        self.set_value(target, step, 1, 1, calc)
    }

    /// *Définir rubrique* / *Insérer résultat du calcul* (SCR-05: 201,
    /// 301, 503).
    fn set_field(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let target = self.field_of(step)?;
        self.set_value(target, step, 0, step.repetition.max(1), calc)
    }

    /// Sets repetition `rep` of `target` to the value of `step`'s `part`.
    fn set_value(
        &mut self,
        target: Option<(u32, Field)>,
        step: &Step,
        part: u16,
        rep: u16,
        calc: &mut dyn Calc,
    ) -> Result<u16, RecordError> {
        let Some((id, field)) = target else {
            return Ok(FIELD_MISSING);
        };
        let Ok(fid) = u16::try_from(id) else {
            return Ok(FIELD_MISSING);
        };
        if field.definition.and_then(|d| d.kind()) != Some(FieldKind::Standard) {
            return Ok(FIELD_NOT_MODIFIABLE);
        }
        let text = match self.eval(step, part, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let o = field.options();
        if !o.global() {
            if !self.has_record()? {
                return Ok(RECORD_MISSING);
            }
            if let Err(c) = self.lock() {
                return Ok(c);
            }
        }
        let range = o.in_range() && o.validate_always() && o.no_override();
        let within = |s: &Option<String>, f: fn(f64, f64) -> bool| {
            s.as_deref()
                .and_then(number)
                .is_none_or(|b| number(&text).is_some_and(|v| f(v, b)))
        };
        if range
            && !text.is_empty()
            && !(within(&field.side.range_low, |v, b| v >= b)
                && within(&field.side.range_high, |v, b| v <= b))
        {
            return Ok(OUT_OF_RANGE);
        }
        let table = self.window().record.table;
        let info = FieldInfo::from_catalog(&self.file, table)?;
        let n = self.windows.len() - 1;
        self.windows[n]
            .record
            .type_value(&mut self.file, &info, fid, rep, &text, self.storage)?;
        Ok(0)
    }

    /// *Définir valeur en série suiv.*
    fn set_next_serial(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let Some((id, _)) = self.field_of(step)? else {
            return Ok(FIELD_MISSING);
        };
        let text = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let table = self.window().record.table;
        set_next_serial_value(&mut self.file, table, id, &text, self.storage)?;
        Ok(0)
    }

    /// *Afficher enreg/requête/page* [First / Last / by calculation].
    fn go_to_record(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let ids = record_ids(&self.file, self.window().record.table)?;
        let target = match step.param {
            1 => ids.first().copied(),
            2 => ids.last().copied(),
            5 => match self.eval(step, 0, calc) {
                Some(Ok(v)) => number(&calc.text(&v))
                    .filter(|n| *n >= 1.0)
                    .and_then(|n| ids.get(n as usize - 1).copied()),
                Some(Err(c)) => return Ok(c),
                None => None,
            },
            _ => return Ok(0),
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let Some(id) = target else {
            return Ok(RECORD_MISSING);
        };
        let w = self.front();
        w.record = Browse::go(w.record.table, id);
        Ok(0)
    }

    // ---- record and window operations, also for [`Calc::step`] ----

    fn lock(&mut self) -> Result<(), u16> {
        let w = self.window();
        let (win, t, id) = (w.id, w.record.table, w.record.id);
        self.locks.open(win, t, id)
    }

    fn release(&mut self) {
        let w = self.window();
        let (win, t, id) = (w.id, w.record.table, w.record.id);
        self.locks.release(win, t, id);
    }

    /// Every window whose record is gone moves to the table's last one.
    fn settle(&mut self) -> Result<(), RecordError> {
        for w in &mut self.windows {
            let ids = record_ids(&self.file, w.record.table)?;
            if !ids.contains(&w.record.id) {
                w.record = Browse::go(w.record.table, ids.last().copied().unwrap_or(0));
            }
        }
        Ok(())
    }

    /// The error a commit of the open record gives for a duplicate in a
    /// field validated « always » unique without override (504).
    fn unique_violation(&self) -> Result<Option<u16>, RecordError> {
        let b = &self.window().record;
        if b.open_state() == 0 {
            return Ok(None);
        }
        let rec = b.record(&self.file)?;
        let value = |r: &Record, f: u16| r.fields.get(&f).and_then(|v| v.get(&1)).cloned();
        let fc = read_fields(&self.file, b.table)?;
        for (&id, f) in &fc.fields {
            let o = f.options();
            let Ok(fid) = u16::try_from(id) else { continue };
            if !(o.unique() && o.validate_always() && o.no_override()) {
                continue;
            }
            let Some(v) = value(&rec, fid).filter(|v| !v.is_empty()) else {
                continue;
            };
            for other in record_ids(&self.file, b.table)? {
                let path = record_path(b.table, other).ok_or(RecordError::NotFound(other))?;
                if other != b.id && value(&read_record(&self.file, &path)?, fid) == Some(v.clone())
                {
                    return Ok(Some(NOT_UNIQUE));
                }
            }
        }
        Ok(None)
    }

    /// *Valider enreg./requêtes*: 504 leaves the record open.
    pub fn commit_records(&mut self) -> Result<u16, RecordError> {
        if let Some(c) = self.unique_violation()? {
            return Ok(c);
        }
        self.with_tx(|tx, f, b, l| tx.commit_record(f, b, l))?;
        self.release();
        Ok(0)
    }

    /// *Nouvel enreg./requête*: the open record is committed first; the new
    /// one is open (and locked) in the front window.
    pub fn new_record(&mut self) -> Result<u16, RecordError> {
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let table = self.window().record.table;
        let how = WriteWith {
            auto: Some(&NO_AUTO),
            ..WriteWith::default()
        };
        let id =
            self.with_tx(|tx, f, _, l| tx.create_record(f, table, &Record::default(), how, l))?;
        self.front().record = Browse::created(table, id);
        Ok(self.lock().err().unwrap_or(0))
    }

    /// *Ouvrir enreg./requête*: 301 when another window holds it.
    pub fn open_record(&mut self) -> Result<u16, RecordError> {
        if !self.has_record()? {
            return Ok(RECORD_MISSING);
        }
        if let Err(c) = self.lock() {
            return Ok(c);
        }
        self.front().record.open();
        Ok(0)
    }

    /// *Dupliquer enreg./requête*: the open record is committed first; the
    /// copy (serials per REC-06) is open as new in the front window.
    pub fn duplicate_record(&mut self) -> Result<u16, RecordError> {
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        if !self.has_record()? {
            return Ok(RECORD_MISSING);
        }
        let (table, src) = (self.window().record.table, self.window().record.id);
        let how = WriteWith {
            auto: Some(&NO_AUTO),
            ..WriteWith::default()
        };
        let id = self.with_tx(|tx, f, _, l| tx.duplicate_record(f, table, src, how, l))?;
        self.front().record = Browse::created(table, id);
        Ok(self.lock().err().unwrap_or(0))
    }

    /// *Supprimer enreg./requête*: the record goes (pending values too);
    /// the one now at its position, or the last, is current.
    pub fn delete_record(&mut self) -> Result<u16, RecordError> {
        if !self.has_record()? {
            return Ok(RECORD_MISSING);
        }
        if let Err(c) = self.lock() {
            return Ok(c);
        }
        let (t, id) = (self.window().record.table, self.window().record.id);
        let at = record_ids(&self.file, t)?
            .iter()
            .position(|&i| i == id)
            .unwrap_or(0);
        self.release();
        self.front().record.revert();
        self.with_tx(|tx, f, _, l| tx.delete_record(f, t, id, l))?;
        let ids = record_ids(&self.file, t)?;
        let next = ids.get(at).or(ids.last()).copied().unwrap_or(0);
        self.front().record = Browse::go(t, next);
        self.settle()?;
        Ok(0)
    }

    /// *Rétablir enreg./requête*: the pending values go; a new record is
    /// deleted (SCR-05 §2: after 504 the record is not kept).
    pub fn revert_record(&mut self) -> Result<u16, RecordError> {
        let was_new = self.window().record.open_state() == 1;
        self.release();
        self.front().record.revert();
        if was_new {
            let (t, id) = (self.window().record.table, self.window().record.id);
            self.with_tx(|tx, f, _, l| tx.delete_record(f, t, id, l))?;
            self.settle()?;
        }
        Ok(0)
    }

    /// *Nouvelle fenêtre*: a window in front on the same record, nothing
    /// open.
    pub fn new_window(&mut self) -> u16 {
        let w = self.window();
        let next = Window {
            id: self.windows.iter().map(|w| w.id).max().unwrap_or(0) + 1,
            record: Browse::go(w.record.table, w.record.id),
            layout: w.layout,
        };
        self.windows.push(next);
        0
    }

    /// *Fermer fenêtre* (front): its locks go. The last window stays.
    pub fn close_window(&mut self) -> u16 {
        if self.windows.len() > 1
            && let Some(w) = self.windows.pop()
        {
            self.locks.close_window(w.id);
        }
        0
    }
}
