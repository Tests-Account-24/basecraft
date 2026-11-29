//! Unsigned arbitrary-precision integers in base 10^9 (little-endian limbs).

use std::cmp::Ordering;

const BASE: u64 = 1_000_000_000;

/// An unsigned integer. Invariant: no most-significant zero limb (zero is empty).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct BigUint(Vec<u32>);

impl BigUint {
    pub(crate) fn zero() -> Self {
        BigUint(Vec::new())
    }

    pub(crate) fn from_u64(mut v: u64) -> Self {
        let mut limbs = Vec::new();
        while v > 0 {
            limbs.push((v % BASE) as u32);
            v /= BASE;
        }
        BigUint(limbs)
    }

    fn trim(mut self) -> Self {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
        self
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    /// Parses a string of ASCII digits (the caller guarantees it).
    pub(crate) fn from_digits(s: &str) -> Self {
        let b = s.as_bytes();
        let mut limbs = Vec::with_capacity(b.len() / 9 + 1);
        let mut end = b.len();
        while end > 0 {
            let start = end.saturating_sub(9);
            let mut v = 0u32;
            for &c in &b[start..end] {
                v = v * 10 + u32::from(c - b'0');
            }
            limbs.push(v);
            end = start;
        }
        BigUint(limbs).trim()
    }

    /// Decimal digits, without leading zeros; `"0"` for zero.
    pub(crate) fn to_digits(&self) -> String {
        let Some((top, rest)) = self.0.split_last() else {
            return "0".to_string();
        };
        let mut s = top.to_string();
        for limb in rest.iter().rev() {
            s.push_str(&format!("{limb:09}"));
        }
        s
    }

    pub(crate) fn num_digits(&self) -> u64 {
        match self.0.last() {
            None => 0,
            Some(top) => {
                (self.0.len() as u64 - 1) * 9 + u64::from(top.checked_ilog10().unwrap_or(0) + 1)
            }
        }
    }

    /// Number of trailing decimal zeros (0 for zero).
    pub(crate) fn trailing_zeros(&self) -> u64 {
        let mut n = 0;
        for &limb in &self.0 {
            if limb == 0 {
                n += 9;
            } else {
                let mut l = limb;
                while l % 10 == 0 {
                    l /= 10;
                    n += 1;
                }
                return n;
            }
        }
        0
    }

    pub(crate) fn is_odd(&self) -> bool {
        self.0.first().is_some_and(|l| l % 2 == 1)
    }

    pub(crate) fn add(&self, o: &Self) -> Self {
        let n = self.0.len().max(o.0.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let s = u64::from(*self.0.get(i).unwrap_or(&0))
                + u64::from(*o.0.get(i).unwrap_or(&0))
                + carry;
            out.push((s % BASE) as u32);
            carry = s / BASE;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        BigUint(out)
    }

    /// `self - o`; requires `self >= o`.
    pub(crate) fn sub(&self, o: &Self) -> Self {
        let mut out = Vec::with_capacity(self.0.len());
        let mut borrow = 0i64;
        for (i, &limb) in self.0.iter().enumerate() {
            let mut d = i64::from(limb) - i64::from(*o.0.get(i).unwrap_or(&0)) - borrow;
            borrow = 0;
            if d < 0 {
                d += BASE as i64;
                borrow = 1;
            }
            out.push(d as u32);
        }
        BigUint(out).trim()
    }

    pub(crate) fn mul(&self, o: &Self) -> Self {
        if self.is_zero() || o.is_zero() {
            return Self::zero();
        }
        let mut acc = vec![0u64; self.0.len() + o.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in o.0.iter().enumerate() {
                let t = acc[i + j] + u64::from(a) * u64::from(b) + carry;
                acc[i + j] = t % BASE;
                carry = t / BASE;
            }
            let mut k = i + o.0.len();
            while carry > 0 {
                let t = acc[k] + carry;
                acc[k] = t % BASE;
                carry = t / BASE;
                k += 1;
            }
        }
        BigUint(acc.into_iter().map(|v| v as u32).collect()).trim()
    }

    pub(crate) fn mul_small(&self, m: u32) -> Self {
        let mut out = Vec::with_capacity(self.0.len() + 1);
        let mut carry = 0u64;
        for &l in &self.0 {
            let t = u64::from(l) * u64::from(m) + carry;
            out.push((t % BASE) as u32);
            carry = t / BASE;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        BigUint(out).trim()
    }

    /// Division by a small non-zero divisor: (quotient, remainder).
    pub(crate) fn div_small(&self, d: u32) -> (Self, u32) {
        let mut out = vec![0u32; self.0.len()];
        let mut rem = 0u64;
        for i in (0..self.0.len()).rev() {
            let cur = rem * BASE + u64::from(self.0[i]);
            out[i] = (cur / u64::from(d)) as u32;
            rem = cur % u64::from(d);
        }
        (BigUint(out).trim(), rem as u32)
    }

    pub(crate) fn pow10(k: u64) -> Self {
        Self::from_u64(1).mul_pow10(k)
    }

    pub(crate) fn mul_pow10(&self, k: u64) -> Self {
        if self.is_zero() {
            return Self::zero();
        }
        let mut limbs = vec![0u32; (k / 9) as usize];
        limbs.extend_from_slice(&self.mul_small(10u32.pow((k % 9) as u32)).0);
        BigUint(limbs)
    }

    /// (self / 10^k, self mod 10^k).
    pub(crate) fn divmod_pow10(&self, k: u64) -> (Self, Self) {
        let shift = (k / 9) as usize;
        if shift >= self.0.len() {
            return (Self::zero(), self.clone());
        }
        let low = BigUint(self.0[..shift].to_vec()).trim();
        let high = BigUint(self.0[shift..].to_vec());
        let small = 10u32.pow((k % 9) as u32);
        let (q, r) = high.div_small(small);
        let rem = BigUint::from_u64(u64::from(r))
            .mul_pow10(shift as u64 * 9)
            .add(&low);
        (q, rem)
    }

    /// (self / d, self mod d); `d` must be non-zero.
    pub(crate) fn divmod(&self, d: &Self) -> (Self, Self) {
        if d.0.len() == 1 {
            let (q, r) = self.div_small(d.0[0]);
            return (q, Self::from_u64(u64::from(r)));
        }
        if self.cmp(d) == Ordering::Less {
            return (Self::zero(), self.clone());
        }
        // Knuth-style normalisation so that the top limb of the divisor is >= BASE/2.
        let top = u64::from(d.0[d.0.len() - 1]);
        let f = (BASE / (top + 1)) as u32;
        let (a, b) = (self.mul_small(f), d.mul_small(f));
        let m = b.0.len();
        let btop = u64::from(b.0[m - 1]);
        let mut q = vec![0u32; a.0.len()];
        let mut rem = Self::zero();
        for i in (0..a.0.len()).rev() {
            rem.0.insert(0, a.0[i]);
            rem = rem.trim();
            if rem.cmp(&b) == Ordering::Less {
                continue;
            }
            let n = rem.0.len();
            let num = if n > m {
                u64::from(rem.0[n - 1]) * BASE + u64::from(rem.0[n - 2])
            } else {
                u64::from(rem.0[n - 1])
            };
            let mut qh = (num / btop).min(BASE - 1) as u32;
            let mut t = b.mul_small(qh);
            while t.cmp(&rem) == Ordering::Greater {
                qh -= 1;
                t = t.sub(&b);
            }
            rem = rem.sub(&t);
            q[i] = qh;
        }
        (BigUint(q).trim(), rem.div_small(f).0)
    }

    /// floor(sqrt(self)).
    pub(crate) fn isqrt(&self) -> Self {
        if self.is_zero() {
            return Self::zero();
        }
        let mut x = Self::pow10(self.num_digits().div_ceil(2));
        loop {
            let y = x.add(&self.divmod(&x).0).div_small(2).0;
            if y.cmp(&x) != Ordering::Less {
                return x;
            }
            x = y;
        }
    }
}

impl Ord for BigUint {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0
            .len()
            .cmp(&o.0.len())
            .then_with(|| self.0.iter().rev().cmp(o.0.iter().rev()))
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_round_trips() {
        let a = BigUint::from_digits("123456789012345678901234567890123456789");
        let b = BigUint::from_digits("98765432109876543210987");
        let p = a.mul(&b);
        let (q, r) = p.add(&BigUint::from_u64(12345)).divmod(&b);
        assert_eq!(q, a);
        assert_eq!(r, BigUint::from_u64(12345));
        assert_eq!(
            BigUint::from_digits("1000000000000000000")
                .isqrt()
                .to_digits(),
            "1000000000"
        );
        let (q, r) = a.divmod_pow10(10);
        assert_eq!(q.to_digits(), "12345678901234567890123456789");
        assert_eq!(r.to_digits(), "123456789");
        assert_eq!(BigUint::from_digits("120000000000").trailing_zeros(), 10);
    }
}
