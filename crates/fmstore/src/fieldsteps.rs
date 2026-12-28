//! The storage-independent rules of the field steps (SCR-13): the serial
//! numbers Replace Field Contents gives the found set. The records, the
//! modes' storage and the field options are the host's.

use crate::options::next_serial;

/// Replace Field Contents with serial numbers over `n` records (SCR-13
/// §2.2, §4): `start`, then each by `by` (REC-06, at least 1), in
/// found-set order; and the value after the last, the field's next value
/// with « update entry options ».
pub fn serials(start: &str, by: impl Into<i64>, n: usize) -> (Vec<String>, String) {
    let by = by.into();
    let mut out = Vec::with_capacity(n);
    let mut next = start.to_string();
    for _ in 0..n {
        let after = next_serial(&next, by);
        out.push(std::mem::replace(&mut next, after));
    }
    (out, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_numbers() {
        // V03: start 100, increment 2; next 120 by 1, then 123.
        assert_eq!(
            serials("100", 2, 3),
            (vec!["100".into(), "102".into(), "104".into()], "106".into())
        );
        assert_eq!(serials("120", 1, 3).1, "123");
        assert_eq!(serials("7", 1, 0), (vec![], "7".into()));
    }
}
