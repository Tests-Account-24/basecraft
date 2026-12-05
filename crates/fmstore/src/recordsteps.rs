//! The storage-independent rules of the record steps (SCR-14): New,
//! Duplicate, Open, Delete and Revert Record. What each step checks, in
//! which order, and which error it gives; the records themselves are the
//! host's ([`Records`]): [`crate::runtime::Runtime`] runs on its file
//! bytes, and an engine on another database can run on its own.
//!
//! Commit Records is the host's [`Records::commit`] alone (its unique
//! « always, no override » check cannot be skipped, §2.2).

use crate::privileges::RecordOp;
use crate::records::RecordError;
use crate::transactions::RECORD_MISSING;

/// The front window's current record and found set, as the record steps
/// see them. Codes are FileMaker error codes.
pub trait Records {
    /// SEC-02 §2.4: `Err(200)` when the session may not do `op` on the
    /// current record (or on a new one, for [`RecordOp::Create`]).
    fn may(&mut self, op: RecordOp) -> Result<(), u16>;
    /// Commits the open record: 0, or the error that leaves it open.
    fn commit(&mut self) -> Result<u16, RecordError>;
    /// Is there a current record?
    fn has_record(&mut self) -> Result<bool, RecordError>;
    /// `Get ( RecordOpenState )`: 0 closed, 1 new and open, 2 open.
    fn open_state(&mut self) -> u8;
    /// Takes the current record for editing: the edit privilege, and
    /// 301 when another window holds it.
    fn lock(&mut self) -> Result<(), u16>;
    /// Gives the current record back (its pending values stay).
    fn release(&mut self);
    /// Opens the current, locked record (state 2 for an existing one):
    /// 0, or the error that keeps it closed.
    fn open(&mut self) -> Result<u16, RecordError>;
    /// Creates a record, a copy of the current one when `copy` (serials
    /// per REC-06): current, new and open, in the found set. 0, or the
    /// error when none was made.
    fn create(&mut self, copy: bool) -> Result<u16, RecordError>;
    /// The open record's pending values go, and it is closed.
    fn discard(&mut self);
    /// Deletes the current record; it leaves every found set, and the
    /// record now at its position (or the last) is current.
    fn delete(&mut self) -> Result<(), RecordError>;
}

/// *Nouvel enreg./requête*: the open record is committed first; the new
/// one is current, open and locked.
pub fn new_record<R: Records + ?Sized>(r: &mut R) -> Result<u16, RecordError> {
    if let Err(c) = r.may(RecordOp::Create) {
        return Ok(c);
    }
    let c = r.commit()?;
    if c != 0 {
        return Ok(c);
    }
    let c = r.create(false)?;
    if c != 0 {
        return Ok(c);
    }
    Ok(r.lock().err().unwrap_or(0))
}

/// *Dupliquer enreg./requête*: the open record is committed first; the
/// copy is current, open as new and locked; 101 without a record.
pub fn duplicate_record<R: Records + ?Sized>(r: &mut R) -> Result<u16, RecordError> {
    if let Err(c) = r.may(RecordOp::Create) {
        return Ok(c);
    }
    let c = r.commit()?;
    if c != 0 {
        return Ok(c);
    }
    if !r.has_record()? {
        return Ok(RECORD_MISSING);
    }
    let c = r.create(true)?;
    if c != 0 {
        return Ok(c);
    }
    Ok(r.lock().err().unwrap_or(0))
}

/// *Ouvrir enreg./requête*: 101 without a record, the lock's error (301
/// when another window holds it).
pub fn open_record<R: Records + ?Sized>(r: &mut R) -> Result<u16, RecordError> {
    if !r.has_record()? {
        return Ok(RECORD_MISSING);
    }
    if let Err(c) = r.lock() {
        return Ok(c);
    }
    r.open()
}

/// *Supprimer enreg./requête* (after its dialog, if any): the record goes,
/// pending values too.
pub fn delete_record<R: Records + ?Sized>(r: &mut R) -> Result<u16, RecordError> {
    if let Err(c) = r.may(RecordOp::Delete) {
        return Ok(c);
    }
    if !r.has_record()? {
        return Ok(RECORD_MISSING);
    }
    if let Err(c) = r.lock() {
        return Ok(c);
    }
    r.release();
    r.discard();
    r.delete()?;
    Ok(0)
}

/// *Rétablir enreg./requête*: the pending values go; a new record is
/// deleted (SCR-05 §2: after 504 the record is not kept).
pub fn revert_record<R: Records + ?Sized>(r: &mut R) -> Result<u16, RecordError> {
    let was_new = r.open_state() == 1;
    r.release();
    r.discard();
    if was_new {
        r.delete()?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A found set of record ids; `open` = (id, new).
    #[derive(Default)]
    struct Mem {
        found: Vec<u32>,
        values: Vec<(u32, String)>,
        pending: Option<String>,
        current: usize,
        open: Option<(u32, bool)>,
        next: u32,
        denied: Option<RecordOp>,
        held: bool,
    }

    impl Records for Mem {
        fn may(&mut self, op: RecordOp) -> Result<(), u16> {
            if self.denied == Some(op) {
                Err(200)
            } else {
                Ok(())
            }
        }
        fn commit(&mut self) -> Result<u16, RecordError> {
            if let (Some((id, _)), Some(v)) = (self.open.take(), self.pending.take()) {
                self.values.push((id, v));
            }
            Ok(0)
        }
        fn has_record(&mut self) -> Result<bool, RecordError> {
            Ok(self.current < self.found.len())
        }
        fn open_state(&mut self) -> u8 {
            self.open.map_or(0, |(_, new)| if new { 1 } else { 2 })
        }
        fn lock(&mut self) -> Result<(), u16> {
            if self.held { Err(301) } else { Ok(()) }
        }
        fn release(&mut self) {}
        fn open(&mut self) -> Result<u16, RecordError> {
            self.open = Some((self.found[self.current], false));
            Ok(0)
        }
        fn create(&mut self, _copy: bool) -> Result<u16, RecordError> {
            self.next += 1;
            self.found.push(self.next);
            self.current = self.found.len() - 1;
            self.open = Some((self.next, true));
            Ok(0)
        }
        fn discard(&mut self) {
            self.pending = None;
            self.open = None;
        }
        fn delete(&mut self) -> Result<(), RecordError> {
            self.found.remove(self.current);
            self.current = self.current.min(self.found.len().saturating_sub(1));
            Ok(())
        }
    }

    #[test]
    fn rules() {
        let mut m = Mem::default();
        // W01: new, open as new, last; revert of a new record deletes it.
        assert_eq!(new_record(&mut m).unwrap(), 0);
        assert_eq!((m.open_state(), m.found.clone()), (1, vec![1]));
        assert_eq!(revert_record(&mut m).unwrap(), 0);
        assert!(m.found.is_empty());
        // Nothing to duplicate, open or delete: 101.
        assert_eq!(duplicate_record(&mut m).unwrap(), RECORD_MISSING);
        assert_eq!(open_record(&mut m).unwrap(), RECORD_MISSING);
        assert_eq!(delete_record(&mut m).unwrap(), RECORD_MISSING);
        // W05: an existing record opens as 2; revert keeps it.
        new_record(&mut m).unwrap();
        m.commit().unwrap();
        assert_eq!(open_record(&mut m).unwrap(), 0);
        assert_eq!(m.open_state(), 2);
        revert_record(&mut m).unwrap();
        assert_eq!((m.open_state(), m.found.len()), (0, 1));
        // Privileges and locks.
        m.denied = Some(RecordOp::Create);
        assert_eq!(new_record(&mut m).unwrap(), 200);
        m.denied = Some(RecordOp::Delete);
        assert_eq!(delete_record(&mut m).unwrap(), 200);
        m.denied = None;
        m.held = true;
        assert_eq!(open_record(&mut m).unwrap(), 301);
        assert_eq!(delete_record(&mut m).unwrap(), 301);
        m.held = false;
        // W03: delete, pending values too.
        m.pending = Some("x".into());
        assert_eq!(delete_record(&mut m).unwrap(), 0);
        assert!(m.found.is_empty() && m.pending.is_none());
    }
}
