//! The storage-independent part of the script interpreter (SCR-02,
//! SCR-03, SCR-05, SCR-10): the call stack, the script parameter and
//! result, `$` and `$$` variables, `Get ( LastError )` and its rules,
//! error capture, Allow User Abort, and where the block steps go.
//!
//! It never runs a step nor evaluates a formula: the host drives it one
//! step at a time ([`crate::runtime::Runtime`] does, and so can an engine
//! on another database), so a run can stop between two steps (a dialog,
//! Pause) and go on later.
//!
//! - [`Session`]: what outlives a run — the `$$` variables — and what is
//!   shared by the whole call stack of one run — `Get ( LastError )`,
//!   error capture, Allow User Abort.
//! - [`Stack`]: the frames. A frame is one script call, with its own
//!   parameter, `$` variables and last sub-script result; the host's own
//!   per-call data is the frame's `body`. No recursion, so 100 000 nested
//!   calls need no native stack (SCR-02 §2.4).
//! - [`control`]: the block steps (If, Else If, Else, End If, Loop, Exit
//!   Loop If, End Loop) over any step list that gives its codes and stored
//!   branch positions ([`Steps`]).

use std::collections::HashMap;
use std::rc::Rc;

use crate::scripts::{COMMENT, ELSE, ELSE_IF, END_IF, END_LOOP, EXIT_LOOP_IF, IF, LOOP};
use crate::transactions::RECORD_MISSING;

/// Variables by (lower-case name, repetition).
pub type Vars<V> = HashMap<(String, i64), V>;

/// A variable's key: names are compared without case.
pub fn key(name: &str, rep: i64) -> (String, i64) {
    (name.to_lowercase(), rep)
}

/// The steps that leave `Get ( LastError )` as it was when they succeed
/// (SCR-03 §2.1: *Si* observed, the other block steps 🔸).
pub const KEEPS_LAST_ERROR: [u16; 7] = [IF, ELSE_IF, ELSE, END_IF, LOOP, EXIT_LOOP_IF, END_LOOP];

/// The `Get ( LastError )` a step that ended with `err` leaves: `None`
/// when it stays (a comment, a block step that succeeds).
pub fn step_error(code: u16, err: u16) -> Option<u16> {
    (err != 0 || (code != COMMENT && !KEEPS_LAST_ERROR.contains(&code))).then_some(err)
}

/// The session's script state.
#[derive(Debug, Clone)]
pub struct Session<V> {
    /// `$$` variables: the file session's (SCR-02 §2.1).
    pub globals: Vars<V>,
    /// `Get ( LastError )`.
    pub last_error: u16,
    /// *Gestion erreurs*: one setting for the whole call stack, not undone
    /// when a sub-script returns (SCR-03 §2.4).
    pub capture: bool,
    /// *Autoriser l'annulation par l'utilisateur*.
    pub user_abort: bool,
}

impl<V> Default for Session<V> {
    fn default() -> Self {
        Session {
            globals: Vars::new(),
            last_error: 0,
            capture: false,
            user_abort: true,
        }
    }
}

/// The error state a trigger's script leaves as it found it (SCR-03,
/// SCR-04): error capture, user abort and `Get ( LastError )`, as the
/// step that fired it left them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    capture: bool,
    user_abort: bool,
    last_error: u16,
}

impl<V> Session<V> {
    /// Before a trigger's script runs.
    pub fn save(&self) -> Saved {
        Saved {
            capture: self.capture,
            user_abort: self.user_abort,
            last_error: self.last_error,
        }
    }

    /// After a trigger's script returned.
    pub fn restore(&mut self, s: Saved) {
        self.capture = s.capture;
        self.user_abort = s.user_abort;
        self.last_error = s.last_error;
    }

    /// A run of an outermost script starts: error capture off (SCR-03
    /// v1.1), user abort on, `Get ( LastError )` 0.
    pub fn launch(&mut self) {
        self.capture = false;
        self.user_abort = true;
        self.last_error = 0;
    }

    /// After a step that gave `err` (`None`: it leaves `Get ( LastError )`,
    /// see [`step_error`]): whether an alert is due — an error with error
    /// capture off, but 101, which has none (SCR-03 §2.3, SCR-05).
    pub fn finish(&mut self, err: Option<u16>) -> bool {
        let Some(err) = err else { return false };
        self.last_error = err;
        err != 0 && err != RECORD_MISSING && !self.capture
    }
}

/// One script call.
#[derive(Debug, Clone)]
pub struct Frame<V, B> {
    pub script: u32,
    /// `Get ( ScriptName )`.
    pub name: Rc<str>,
    /// The host's own data for the call (its steps, …).
    pub body: B,
    /// The step to run next (the host's convention).
    pub pc: usize,
    /// `Get ( ScriptParameter )`.
    pub param: V,
    /// `Get ( ScriptResult )`: the last sub-script's result, `None` when
    /// empty.
    pub result: Option<V>,
    /// `$` variables.
    pub locals: Vars<V>,
}

impl<V, B> Frame<V, B> {
    /// A call of `script` with `param`: no result yet, no locals.
    pub fn new(script: u32, name: Rc<str>, body: B, param: V) -> Self {
        Frame {
            script,
            name,
            body,
            pc: 0,
            param,
            result: None,
            locals: Vars::new(),
        }
    }
}

/// The call stack, outermost first.
#[derive(Debug, Clone)]
pub struct Stack<V, B> {
    pub frames: Vec<Frame<V, B>>,
}

impl<V, B> Default for Stack<V, B> {
    fn default() -> Self {
        Stack { frames: vec![] }
    }
}

impl<V, B> Stack<V, B> {
    /// *Exécuter script*: a new call on top.
    pub fn push(&mut self, f: Frame<V, B>) {
        self.frames.push(f);
    }

    /// The top call goes.
    pub fn pop(&mut self) -> Option<Frame<V, B>> {
        self.frames.pop()
    }

    /// *Fin de script*, or the last step: the top call goes and its caller
    /// reads `result` as `Get ( ScriptResult )` (SCR-02 §2.2); without *Fin
    /// de script* (`None`) it keeps the one it had (v1.1.2 §2.7).
    pub fn ret(&mut self, result: Option<V>) -> Option<Frame<V, B>> {
        let f = self.frames.pop();
        if let Some(caller) = self.frames.last_mut().filter(|_| result.is_some()) {
            caller.result = result;
        }
        f
    }

    /// *Interrompre script*: the whole stack goes (SCR-02 §2.3).
    pub fn halt(&mut self) -> Vec<Frame<V, B>> {
        std::mem::take(&mut self.frames)
    }

    pub fn top(&self) -> Option<&Frame<V, B>> {
        self.frames.last()
    }

    pub fn top_mut(&mut self) -> Option<&mut Frame<V, B>> {
        self.frames.last_mut()
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// `Get ( ScriptParameter )`; `None` outside a script.
    pub fn param(&self) -> Option<&V> {
        self.top().map(|f| &f.param)
    }

    /// `Get ( ScriptResult )`; `None` when empty.
    pub fn result(&self) -> Option<&V> {
        self.top().and_then(|f| f.result.as_ref())
    }

    /// `Get ( ScriptName )`; empty outside a script.
    pub fn name(&self) -> &str {
        self.top().map_or("", |f| &f.name)
    }

    /// A `$$` (session) or `$` (current call) variable; `None` when unset.
    pub fn variable<'a>(&'a self, s: &'a Session<V>, name: &str, rep: i64) -> Option<&'a V> {
        variable(&s.globals, self.top().map(|f| &f.locals), name, rep)
    }

    /// Sets a variable; a `$` outside a script is dropped.
    pub fn set_variable(&mut self, s: &mut Session<V>, name: &str, rep: i64, v: V) {
        set_variable(
            &mut s.globals,
            self.top_mut().map(|f| &mut f.locals),
            name,
            rep,
            v,
        );
    }
}

/// A variable from `globals` (`$$`) or `locals` (`$`, `None` outside a
/// script).
pub fn variable<'a, V>(
    globals: &'a Vars<V>,
    locals: Option<&'a Vars<V>>,
    name: &str,
    rep: i64,
) -> Option<&'a V> {
    let vars = if name.starts_with("$$") {
        Some(globals)
    } else {
        locals
    };
    vars?.get(&key(name, rep))
}

/// Sets a variable in `globals` (`$$`) or `locals` (`$`; dropped when
/// `None`).
pub fn set_variable<V>(
    globals: &mut Vars<V>,
    locals: Option<&mut Vars<V>>,
    name: &str,
    rep: i64,
    v: V,
) {
    let vars = if name.starts_with("$$") {
        Some(globals)
    } else {
        locals
    };
    if let Some(vars) = vars {
        vars.insert(key(name, rep), v);
    }
}

/// What [`control`] needs of a step list.
pub trait Steps {
    fn count(&self) -> usize;
    fn code(&self, i: usize) -> u16;
    fn enabled(&self, i: usize) -> bool;
    /// Block step `i`'s stored branch position
    /// ([`crate::scripts::link_branches`]); `None` in an unclosed block.
    fn target(&self, i: usize) -> Option<usize>;
}

impl Steps for [crate::scripts::Step] {
    fn count(&self) -> usize {
        <[_]>::len(self)
    }
    fn code(&self, i: usize) -> u16 {
        self[i].code
    }
    fn enabled(&self, i: usize) -> bool {
        self[i].enabled
    }
    fn target(&self, i: usize) -> Option<usize> {
        Some(usize::from(self[i].param))
    }
}

/// Where block step `pc` sends the run (SCR-10): the next step to run, or
/// `None` when it is not a block step. `test(i)` is step `i`'s condition
/// (an error is false 🔸). A position past the end ends the script.
///
/// - If, false: the Else Ifs it points to are tested in turn; the first
///   true one runs, else the step after the Else or End If;
/// - Else If, Else (reached after a branch ran): past the End If;
/// - Exit Loop If, true: past its End Loop; End Loop: back after its Loop;
/// - End If, Loop: the next step.
pub fn control<S: Steps + ?Sized>(
    steps: &S,
    pc: usize,
    mut test: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let past = |t: Option<usize>| t.map_or(usize::MAX, |t| t + 1);
    Some(match steps.code(pc) {
        IF => {
            if test(pc) {
                return Some(pc + 1);
            }
            let mut pos = steps.target(pc);
            for _ in 0..steps.count() {
                match pos {
                    Some(p)
                        if p < steps.count() && steps.code(p) == ELSE_IF && steps.enabled(p) =>
                    {
                        if test(p) {
                            break;
                        }
                        pos = steps.target(p);
                    }
                    _ => break,
                }
            }
            past(pos)
        }
        ELSE_IF | ELSE => {
            let mut pos = steps.target(pc);
            for _ in 0..steps.count() {
                match pos {
                    Some(p) if p < steps.count() && matches!(steps.code(p), ELSE_IF | ELSE) => {
                        pos = steps.target(p);
                    }
                    _ => break,
                }
            }
            past(pos)
        }
        EXIT_LOOP_IF if test(pc) => past(steps.target(pc)),
        END_LOOP => steps.target(pc).map_or(pc + 1, |t| t + 1),
        EXIT_LOOP_IF | END_IF | LOOP => pc + 1,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct L(Vec<(u16, Option<usize>)>);
    impl Steps for L {
        fn count(&self) -> usize {
            self.0.len()
        }
        fn code(&self, i: usize) -> u16 {
            self.0[i].0
        }
        fn enabled(&self, _: usize) -> bool {
            true
        }
        fn target(&self, i: usize) -> Option<usize> {
            self.0[i].1
        }
    }

    #[test]
    fn blocks_and_stack() {
        // 0 If → 2; 1 x; 2 Else If → 4; 3 x; 4 Else → 6; 5 x; 6 End If
        let s = L(vec![
            (IF, Some(2)),
            (0, None),
            (ELSE_IF, Some(4)),
            (0, None),
            (ELSE, Some(6)),
            (0, None),
            (END_IF, None),
        ]);
        assert_eq!(control(&s, 0, |_| true), Some(1));
        assert_eq!(control(&s, 0, |i| i == 2), Some(3));
        assert_eq!(control(&s, 0, |_| false), Some(5));
        assert_eq!(control(&s, 2, |_| true), Some(7));
        assert_eq!(control(&s, 1, |_| true), None);
        let mut st: Stack<i32, ()> = Stack::default();
        let mut se: Session<i32> = Session::default();
        st.set_variable(&mut se, "$x", 1, 1);
        assert_eq!(st.variable(&se, "$X", 1), None);
        st.push(Frame::new(1, "a".into(), (), 7));
        st.set_variable(&mut se, "$X", 1, 2);
        st.set_variable(&mut se, "$$G", 1, 3);
        st.push(Frame::new(2, "b".into(), (), 8));
        assert_eq!(
            (st.variable(&se, "$x", 1), st.variable(&se, "$$g", 1)),
            (None, Some(&3))
        );
        st.ret(Some(9));
        assert_eq!(
            (st.result(), st.param(), st.name()),
            (Some(&9), Some(&7), "a")
        );
        assert!(!se.finish(Some(101)) && se.finish(Some(401)) && !se.finish(None));
        assert_eq!(
            (se.last_error, step_error(IF, 0), step_error(IF, 5)),
            (401, None, Some(5))
        );
    }
}
