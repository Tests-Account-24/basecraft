//! Exact decimal number: a signed fixed-point value with 12 decimals.
//!
//! ponytail: 12 fixed decimals covers every CAL-15 vector (inputs have at
//! most 9 decimals, results 6); general number semantics belong to CAL-02.

use crate::AsLocale;
use std::fmt::Write as _;

/// Number of units per 1.
pub const SCALE: i128 = 1_000_000_000_000;
/// Units per microsecond.
const PER_MICRO: i128 = SCALE / 1_000_000;
/// 10^22, far past any date or time: from there a number is out of range
/// where one is expected. Below, a sum or a time does not overflow.
pub const LIMIT: i128 = 10_000_000_000_000_000_000_000 * SCALE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Num(pub i128);

impl Num {
    pub const ZERO: Num = Num(0);

    pub fn from_int(i: i128) -> Num {
        Num(i * SCALE)
    }
    pub fn from_micros(us: i128) -> Num {
        Num(us * PER_MICRO)
    }
    /// Truncated toward zero to whole microseconds (§2.1 "Microsecond precision").
    pub fn to_micros(self) -> i128 {
        self.0 / PER_MICRO
    }
    pub fn trunc(self) -> i128 {
        self.0 / SCALE
    }
    pub fn floor(self) -> i128 {
        self.0.div_euclid(SCALE)
    }
    pub fn out_of_range(self) -> bool {
        self.0.abs() >= LIMIT
    }
    pub fn plus(self, o: Num) -> Num {
        Num(self.0 + o.0)
    }
    pub fn minus(self, o: Num) -> Num {
        Num(self.0 - o.0)
    }
    pub fn negated(self) -> Num {
        Num(-self.0)
    }
    pub fn times(self, o: Num) -> Num {
        let (q, r) = (self.0 / SCALE, self.0 % SCALE);
        Num(q * o.0 + r * o.0 / SCALE)
    }
    /// `None` on division by zero (CAL-02, not specified here).
    pub fn divided(self, o: Num) -> Option<Num> {
        if o.0 == 0 {
            return None;
        }
        Some(Num(self.0 * SCALE / o.0))
    }

    /// Renders the number as in the *Number* column: locale decimal
    /// separator, no leading zero (`,5`), trailing zeros removed.
    pub fn render(self, loc: impl AsLocale) -> String {
        let mut s = String::new();
        if self.0 < 0 {
            s.push('-');
        }
        let a = self.0.unsigned_abs();
        let (int, frac) = (a / SCALE as u128, a % SCALE as u128);
        if int != 0 || frac == 0 {
            let _ = write!(s, "{int}");
        }
        if frac != 0 {
            let digits = format!("{frac:012}");
            s.push(loc.decimal_sep());
            s.push_str(digits.trim_end_matches('0'));
        }
        s
    }

    /// Parses `[-]digits[SEP digits]` or `[-]SEP digits` exactly (extra
    /// decimals beyond 12 are truncated). Used for numeric literals and
    /// for the expected *Number* cells.
    pub fn parse_exact(s: &str, sep: char) -> Option<Num> {
        let (neg, s) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let (i, f) = match s.split_once(sep) {
            Some((i, f)) => (i, f),
            None => (s, ""),
        };
        if (i.is_empty() && f.is_empty()) || !i.chars().chain(f.chars()).all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let mut v: i128 = 0;
        for c in i.chars() {
            v = v.checked_mul(10)?.checked_add(i128::from(c as u8 - b'0'))?;
        }
        let mut v = v.checked_mul(SCALE)?;
        let mut unit = SCALE;
        for c in f.chars().take(12) {
            unit /= 10;
            v += i128::from(c as u8 - b'0') * unit;
        }
        Some(Num(if neg { -v } else { v }))
    }

    /// Text → number (CAL-02 territory, minimal rule — see REPORT.md):
    /// digits are kept, the first locale decimal separator starts the
    /// fraction, a `-` before the first digit makes it negative, every
    /// other character is ignored. `None` when there is no digit.
    pub fn from_text(s: &str, loc: impl AsLocale) -> Option<Num> {
        let (mut int, mut frac, mut neg, mut in_frac, mut any) =
            (String::new(), String::new(), false, false, false);
        for c in s.chars() {
            if c.is_ascii_digit() {
                any = true;
                if in_frac { &mut frac } else { &mut int }.push(c);
            } else if c == loc.decimal_sep() && !in_frac {
                in_frac = true;
            } else if c == '-' && !any {
                neg = true;
            }
        }
        if !any {
            return None;
        }
        let int = if int.is_empty() { "0".to_string() } else { int };
        let n = Num::parse_exact(&format!("{int}.{frac}"), '.')?;
        Some(if neg { n.negated() } else { n })
    }
}
