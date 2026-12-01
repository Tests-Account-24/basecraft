//! REC-06 §2.4–§2.5: the values of `Get ( UUID )` and `Get ( UUIDNumber )`.
//!
//! The random bits come from [`crate::Context::random`], so a context with
//! a fixed seed ([`crate::MemoryContext::seed`]) gives fixed values.

/// 16 random bytes with the marks of a random UUID: version 4 (byte 6
/// `4x`) and the RFC 4122 variant (byte 8 `8x`–`Bx`).
pub fn uuid_bytes(random: &mut dyn FnMut() -> u64) -> [u8; 16] {
    let mut b = [0; 16];
    b[..8].copy_from_slice(&random().to_be_bytes());
    b[8..].copy_from_slice(&random().to_be_bytes());
    b[6] = b[6] & 0x0F | 0x40;
    b[8] = b[8] & 0x3F | 0x80;
    b
}

/// The bytes in the order FileMaker writes them: the two bytes of the
/// third group swapped, so that the `4` is its third character.
/// 🔸 The first two groups are written as they are.
fn text_order(b: &[u8; 16]) -> [u8; 16] {
    let mut t = *b;
    t.swap(6, 7);
    t
}

/// `Get ( UUID )`: 8-4-4-4-12 uppercase hex digits.
pub fn uuid_text(b: &[u8; 16]) -> String {
    let h: String = text_order(b).iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// `Get ( UUIDNumber )` (CAL-37 Annex A): 64 random `prefix` bits then the
/// UUID bytes in text order, read as one big-endian integer below 2^192,
/// in decimal without leading zeros (so 58 digits or fewer). Text order
/// puts the version nibble in the high half of byte 7 of the low 128
/// bits, the GUID memory layout: bits 71–68 = `0100`, and the variant
/// byte 8 gives bits 63–62 = `10`; the other 186 bits are random.
/// 🔸 The order of the other bytes.
pub fn uuid_number(prefix: [u8; 8], b: &[u8; 16]) -> String {
    let mut n: Vec<u8> = prefix.iter().chain(&text_order(b)).copied().collect();
    let mut digits = Vec::new();
    while n.iter().any(|&x| x != 0) {
        let mut rem = 0u32;
        for x in n.iter_mut() {
            let cur = rem * 256 + u32::from(*x);
            *x = (cur / 10) as u8;
            rem = cur % 10;
        }
        digits.push(char::from(b'0' + rem as u8));
    }
    if digits.is_empty() {
        digits.push('0');
    }
    digits.iter().rev().collect()
}
