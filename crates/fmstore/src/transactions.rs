//! REC-07 v1.2: transactions and record locking between windows, as the
//! calls a script runtime makes (the interpreter is [`crate::runtime`]).
//!
//! - [`Transaction`]: one per session (v1.2 §2.7: a sub-script sees and
//!   reverts its caller's block). *Ouvrir une transaction*
//!   ([`Transaction::open`]) sets `Get ( TransactionOpenState )` to 1,
//!   *Valider la transaction* ([`Transaction::commit`]) back to 0. The
//!   record operations of the block go through it
//!   ([`Transaction::create_record`], [`Transaction::commit_record`],
//!   [`Transaction::delete_record`]): they are written at once and logged,
//!   and *Annuler la transaction* ([`Transaction::revert`]) undoes the log
//!   in reverse (a new record goes, a changed one gets its old values, a
//!   deleted one comes back with its id), then tells the runtime to go on
//!   after the matching *Valider la transaction* ([`Flow::AfterCommit`]).
//!   Serial numbers (`0C`) and global values (`t/08`) are not in the log:
//!   a revert keeps them (X02, X13). *Valider enreg./requêtes* inside a
//!   block ([`Transaction::commit_record`]) does not end it (X07).
//! - Revert on error ([`Transaction::error`]): on at the start of every
//!   script ([`Transaction::new`]); an error for which [`reverts_on_error`]
//!   holds reverts at once. `Get ( LastError )` is the runtime's: it keeps
//!   the step's error across the jump (X09), while the *Annuler la
//!   transaction* step itself leaves 0 (X02).
//! - [`check_blocks`]: the script editor's refusal of unbalanced or
//!   nested blocks (X14).
//! - [`Locks`]: a record opened in one window is locked for the other
//!   windows of the session (X10, error 301).
//!
//! 🔸 Writing at once and undoing on revert is observably the same as
//! holding the changes until the commit for one local user; a crash in
//! the middle of a block is not modelled (STO-05).

use std::collections::BTreeMap;

use crate::record::{Record, read_record};
use crate::records::{
    Browse, RecordError, WriteWith, create_record_with, delete_record, duplicate_record_with,
    record_path, restore_record, update_record_with,
};
use crate::update::Layout;

/// `Get ( LastError )` of a step on a record that does not exist (*Afficher
/// enreg/requête/page* to record 9999, X03).
pub const RECORD_MISSING: u16 = 101;
/// `Get ( LastError )` of *Définir rubrique* into a calculation (X09).
pub const FIELD_NOT_MODIFIABLE: u16 = 201;
/// `Get ( LastError )` of opening or changing a record another window holds
/// (X10).
pub const RECORD_LOCKED: u16 = 301;
/// The editor's alert for a bad transaction block (§2.1).
pub const INVALID_STEP: &str = "Action de script incorrecte.";

/// Whether error `code`, inside a block with revert on error on, reverts
/// the transaction. 201 does, 101 does not (§2.4). 🔸 Only those two were
/// observed; chosen: every other non-zero code does too (the spec's guess
/// is "errors of steps that change data"; 101 is the one navigation error
/// known).
pub fn reverts_on_error(code: u16) -> bool {
    code != 0 && code != RECORD_MISSING
}

/// Where the script goes after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// The next step.
    Continue,
    /// The step after the block's *Valider la transaction*, which is
    /// skipped (§2.3).
    AfterCommit,
}

/// One logged change, undone by a revert.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Undo {
    /// A record created in the block: deleted.
    Created { table: u32, id: u32 },
    /// A record changed or deleted in the block: put back as it was.
    Restore { table: u32, id: u32, rec: Record },
}

/// A script's transaction state (§4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    open: bool,
    revert_on_error: bool,
    undo: Vec<Undo>,
}

impl Default for Transaction {
    fn default() -> Self {
        Self::new()
    }
}

impl Transaction {
    /// The start of a script: no transaction, revert on error on (X12; it
    /// does not carry over from an earlier script).
    pub fn new() -> Self {
        Self {
            open: false,
            revert_on_error: true,
            undo: Vec::new(),
        }
    }

    /// `Get ( TransactionOpenState )`.
    pub fn open_state(&self) -> u8 {
        u8::from(self.open)
    }

    pub fn revert_on_error(&self) -> bool {
        self.revert_on_error
    }

    /// *Définir Annuler la transaction sur erreur [Oui/Non]*.
    pub fn set_revert_on_error(&mut self, on: bool) {
        self.revert_on_error = on;
    }

    /// *Ouvrir une transaction*. 🔸 Already open cannot happen: the editor
    /// refuses nested blocks ([`check_blocks`]); the block goes on.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// *Valider la transaction*: the record `b` shows is committed, the
    /// block's changes are kept and the state goes to 0.
    pub fn commit(
        &mut self,
        file: &mut Vec<u8>,
        b: &mut Browse,
        layout: Layout,
    ) -> Result<(), RecordError> {
        self.commit_record(file, b, layout)?;
        self.open = false;
        self.undo.clear();
        Ok(())
    }

    /// *Annuler la transaction*: `b`'s pending values are dropped and every
    /// record change since *Ouvrir une transaction* is undone, last first;
    /// serial numbers and globals stay. Outside a block, nothing
    /// ([`Flow::Continue`]).
    pub fn revert(
        &mut self,
        file: &mut Vec<u8>,
        b: &mut Browse,
        layout: Layout,
    ) -> Result<Flow, RecordError> {
        if !self.open {
            return Ok(Flow::Continue);
        }
        b.revert();
        while let Some(u) = self.undo.pop() {
            match u {
                Undo::Created { table, id } => delete_record(file, table, id, layout)?,
                Undo::Restore { table, id, rec } => restore_record(file, table, id, &rec, layout)?,
            }
        }
        self.open = false;
        Ok(Flow::AfterCommit)
    }

    /// A step inside the script ended with error `code`: in an open block
    /// with revert on error on, [`reverts_on_error`] decides whether the
    /// transaction is reverted (and the script jumps).
    pub fn error(
        &mut self,
        code: u16,
        file: &mut Vec<u8>,
        b: &mut Browse,
        layout: Layout,
    ) -> Result<Flow, RecordError> {
        if self.open && self.revert_on_error && reverts_on_error(code) {
            self.revert(file, b, layout)
        } else {
            Ok(Flow::Continue)
        }
    }

    /// [`create_record_with`], logged inside a block.
    pub fn create_record(
        &mut self,
        file: &mut Vec<u8>,
        table: u32,
        rec: &Record,
        how: WriteWith<'_>,
        layout: Layout,
    ) -> Result<u32, RecordError> {
        let id = create_record_with(file, table, rec, how, layout)?;
        if self.open {
            self.undo.push(Undo::Created { table, id });
        }
        Ok(id)
    }

    /// *Valider enreg./requêtes*: [`Browse::commit`], logged inside a
    /// block, which stays open (X07).
    pub fn commit_record(
        &mut self,
        file: &mut Vec<u8>,
        b: &mut Browse,
        layout: Layout,
    ) -> Result<(), RecordError> {
        if self.open && b.can_revert() {
            self.keep(file, b.table, b.id)?;
        }
        b.commit(file, layout)
    }

    /// [`duplicate_record_with`], logged inside a block.
    pub fn duplicate_record(
        &mut self,
        file: &mut Vec<u8>,
        table: u32,
        src: u32,
        how: WriteWith<'_>,
        layout: Layout,
    ) -> Result<u32, RecordError> {
        let id = duplicate_record_with(file, table, src, how, layout)?;
        if self.open {
            self.undo.push(Undo::Created { table, id });
        }
        Ok(id)
    }

    /// [`delete_record`], logged inside a block.
    pub fn delete_record(
        &mut self,
        file: &mut Vec<u8>,
        table: u32,
        id: u32,
        layout: Layout,
    ) -> Result<(), RecordError> {
        if self.open {
            self.keep(file, table, id)?;
        }
        delete_record(file, table, id, layout)
    }

    /// [`update_record_with`], logged inside a block.
    pub fn update_record(
        &mut self,
        file: &mut Vec<u8>,
        table: u32,
        id: u32,
        rec: &Record,
        how: WriteWith<'_>,
        layout: Layout,
    ) -> Result<(), RecordError> {
        if self.open {
            self.keep(file, table, id)?;
        }
        update_record_with(file, table, id, rec, how, layout)
    }

    fn keep(&mut self, file: &[u8], table: u32, id: u32) -> Result<(), RecordError> {
        let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
        let rec = read_record(file, &path)?;
        self.undo.push(Undo::Restore { table, id, rec });
        Ok(())
    }
}

/// A step as the script editor's block check sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Open,
    Commit,
    Revert,
    Other,
}

/// The script editor's check on save (§2.1, X14): every *Ouvrir une
/// transaction* is closed by a *Valider la transaction* before the next
/// one and before the end, and *Annuler la transaction* sits inside a
/// block. Otherwise the script is not saved: [`INVALID_STEP`].
/// 🔸 A *Valider la transaction* without a block was not tested; chosen:
/// refused too (unbalanced, §4).
pub fn check_blocks(steps: &[StepKind]) -> Result<(), &'static str> {
    let mut open = false;
    for s in steps {
        match (s, open) {
            (StepKind::Open, false) => open = true,
            (StepKind::Commit, true) => open = false,
            (StepKind::Revert, true) | (StepKind::Other, _) => {}
            _ => return Err(INVALID_STEP),
        }
    }
    if open { Err(INVALID_STEP) } else { Ok(()) }
}

/// The record locks of one session's windows (§2.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Locks {
    /// (table, record id) → the window holding it.
    held: BTreeMap<(u32, u32), u32>,
}

impl Locks {
    /// Opening record `id` of `table` for editing from `window` (*Ouvrir
    /// enreg./requête*, or a change to one of its fields, which opens it
    /// first): [`RECORD_LOCKED`] when another window holds it, and then the
    /// caller changes nothing (X10). Typing into a global opens no record
    /// (REC-02 §2.2) and needs no lock.
    pub fn open(&mut self, window: u32, table: u32, id: u32) -> Result<(), u16> {
        match self.held.get(&(table, id)) {
            Some(&w) if w != window => Err(RECORD_LOCKED),
            _ => {
                self.held.insert((table, id), window);
                Ok(())
            }
        }
    }

    /// The window holding a record, if any.
    pub fn holder(&self, table: u32, id: u32) -> Option<u32> {
        self.held.get(&(table, id)).copied()
    }

    /// The record is committed or reverted in `window`: its lock goes.
    pub fn release(&mut self, window: u32, table: u32, id: u32) {
        if self.holder(table, id) == Some(window) {
            self.held.remove(&(table, id));
        }
    }

    /// `window` is closed: every lock it holds goes.
    pub fn close_window(&mut self, window: u32) {
        self.held.retain(|_, w| *w != window);
    }
}
