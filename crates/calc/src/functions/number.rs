//! The number functions calc still answers itself; the CAL-12 ones and
//! `Mod` are cal01's.

use crate::error::EvalError;
use crate::eval::{Evaluator, R};
use crate::num::Num;
use crate::value::Value;

pub fn pi(ev: &mut Evaluator, _: &[Value]) -> R {
    Ok(Value::Number(Num::pi(&ev.prec)))
}

/// A random u64 from std's per-process random hasher keys.
// ponytail: not cryptographic; fine for Random and Get(UUID).
pub fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.finish()
}

/// `Random` on cal01 (CAL-12 §2.7: 20 significant digits in [0, 1)).
pub fn random(_: &mut Evaluator, _: &[Value]) -> R {
    let loc = crate::value::current_locale();
    let out = cal01::evaluate("Random", loc, &mut cal01::MemoryContext::default());
    match out.result {
        Ok(v) => Ok(super::from_cal01(v, loc)),
        Err(c) => Err(EvalError::new(c, "Random")),
    }
}
