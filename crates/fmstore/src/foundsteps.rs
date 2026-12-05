//! The storage-independent rules of the steps that move in or cut the
//! found set: where Go to Record goes (SCR-11 §2.8), and how many records
//! Omit Multiple omits (SCR-15). Positions are 0-based; the found set,
//! the page list or the find requests are the host's.

/// Go to Record's destination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dest {
    First,
    Last,
    Previous,
    Next,
    /// By calculation: its number, from 1.
    Nth(f64),
}

/// The position Go to Record goes to among `len` from `cur`; `None`
/// when there is none (101, or out of the loop with « Exit after last »
/// for Previous and Next).
pub fn record_target(to: Dest, len: usize, cur: usize) -> Option<usize> {
    match to {
        Dest::First => (len > 0).then_some(0),
        Dest::Last => len.checked_sub(1),
        Dest::Previous => cur.checked_sub(1).filter(|_| len > 0),
        Dest::Next => Some(cur + 1).filter(|&n| n < len),
        Dest::Nth(n) => (n >= 1.0 && (n as usize) <= len).then(|| n as usize - 1),
    }
}

/// How many records Omit Multiple omits from `current` among `len`:
/// `count`, the calculation's number truncated (1 without a
/// calculation, `None` when it is no number), at most what remains; 0
/// for nothing (below 1, no number).
pub fn omit_count(count: Option<f64>, len: usize, current: usize) -> usize {
    let count = count.unwrap_or(0.0);
    let max = len.saturating_sub(current);
    if count >= 1.0 {
        (count as usize).min(max)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_and_counts() {
        assert_eq!(record_target(Dest::First, 0, 0), None);
        assert_eq!(record_target(Dest::Last, 3, 0), Some(2));
        assert_eq!(record_target(Dest::Previous, 3, 0), None);
        assert_eq!(record_target(Dest::Next, 3, 2), None);
        assert_eq!(record_target(Dest::Next, 3, 1), Some(2));
        assert_eq!(record_target(Dest::Nth(2.7), 3, 0), Some(1));
        assert_eq!(record_target(Dest::Nth(0.5), 3, 0), None);
        assert_eq!(record_target(Dest::Nth(4.0), 3, 0), None);
        // SCR-15: Omit Multiple [2] from position 3 of 68.
        assert_eq!(omit_count(Some(2.0), 68, 2), 2);
        assert_eq!(omit_count(Some(9.0), 3, 1), 2);
        assert_eq!(omit_count(Some(0.0), 3, 0), 0);
        assert_eq!(omit_count(None, 3, 0), 0);
    }
}
