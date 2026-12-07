//! SEC-01 v1.0: accounts and authentication, **reading and checking only**.
//!
//! - [`read_accounts`]: the account records of catalogue `17/01` (§2.6):
//!   name, verifier, password-set time and flags, privilege set,
//!   description;
//! - [`verify`]: a password against an account's verifier (§2.5):
//!   PBKDF2-HMAC-SHA1 of the masked UTF-16BE NFD password;
//! - [`find`] / [`login`]: the matching rules of the login dialog (§2.3,
//!   §2.8), [`check_change`] the forced change's rules (§2.4),
//!   [`MAX_ATTEMPTS`];
//! - [`sha1`] (cal01's), [`hmac_sha1`] (RFC 2104), [`pbkdf2_sha1`]
//!   (RFC 8018).
//!
//! Out of scope by design: writing accounts. Key `04` (§2.7, the integrity
//! tag) has no known formula, so FileMaker would refuse any account record
//! written here: nothing in this module writes.
//!
//! Limits:
//! - [`nfd`] decomposes Latin-1 Supplement and Latin Extended-A
//!   (U+00C0–U+017F) only and does not reorder combining marks; a caller
//!   with a full UAX #15 normaliser passes the NFD text (NFD is
//!   idempotent, so it is unchanged here);
//! - the guest name (`10/00`–`10/01`, 🔸) is read as a text node when it
//!   decodes, else left empty.

use crate::stream::{FileError, Key};
use crate::tables::{Items, get, get_text, items_under, parse_key_number};

/// The accounts catalogue `17/01` (§2.6).
pub const CATALOGUE: [u8; 2] = [0x17, 0x01];
/// `17/01/05/<n>`: account *n*.
const ENTRIES: u8 = 0x05;
const DESCRIPTION: u8 = 0x03;
const VERIFIER: u8 = 0x06;
const SET_TIME: u8 = 0x0A;
const PRIVILEGE_SET: u8 = 0x0B;
const NAME: u8 = 0x10;

/// Account 1 is `[Invité]`, 2 `Admin` in a new file.
pub const GUEST: u32 = 1;
/// Key `0A` micro-seconds: the account is inactive (2^19).
pub const INACTIVE: u32 = 1 << 19;
/// Key `0A` micro-seconds: a password change is required (2^18).
pub const CHANGE_REQUIRED: u32 = 1 << 18;
/// Failed logins allowed per opening (§2.3, §2.8).
pub const MAX_ATTEMPTS: u32 = 4;

/// The fixed 30-byte mask XORed over the UTF-16BE password (§2.5).
pub const MASK: [u8; 30] = [
    0x46, 0x69, 0x6C, 0x65, 0x4D, 0x61, 0x6B, 0x65, 0x72, 0x2C, 0x20, 0x49, 0x6E, 0x63, 0x2E, 0x00,
    0xCA, 0x3C, 0x23, 0x90, 0xA5, 0x5B, 0x71, 0x74, 0xB6, 0x1D, 0xF5, 0xB2, 0x6D, 0x00,
];

/// The login dialog's alert (§2.3), also for a wrong old password (§2.4).
pub const REFUSED: &str =
    "Le nom de compte et le mot de passe fournis ne permettent pas d'accéder à ce fichier.";
/// §2.4: new = old.
pub const SAME_PASSWORD: &str =
    "Le nouveau mot de passe doit être différent de l'ancien mot de passe.";
/// §2.1: new ≠ confirmation.
pub const MISMATCH: &str = "Les mots de passe indiqués dans les champs “Nouveau mot de passe” et “Retapez le nouveau mot de passe” ne concordent pas. Réessayez.";
/// §2.4: the forced change dialog's title and text.
pub const CHANGE_TITLE: &str = "Modifier mot de passe";
pub const CHANGE_TEXT: &str = "Vous devez modifier le mot de passe de votre compte FileMaker avant d'ouvrir ce fichier.  Veuillez entrer votre ancien mot de passe une fois et votre nouveau mot de passe deux fois.";
/// §2.3: the guest button (only while `[Invité]` is active).
pub const GUEST_BUTTON: &str = "Se connecter en tant qu'invité";

/// Key `0A` (§2.6): the time the password was set; the fraction of a
/// second carries the flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// Whole seconds of the day.
    pub seconds: u32,
    /// The fraction, in micro-seconds: [`INACTIVE`] + [`CHANGE_REQUIRED`].
    pub micros: u32,
}

impl SetTime {
    /// A length byte, then a timestamp key (REC-04 §2.3): the 3-byte date
    /// part (`0x800000 + year × 1024 + month × 64 + day`), then the number
    /// key of the seconds (`80`, the count of integer digits, each digit
    /// + 1 as a nibble, a `0` nibble ending an odd count).
    pub fn decode(v: &[u8]) -> Option<Self> {
        let (&n, rest) = v.split_first()?;
        let k = rest.get(..usize::from(n))?;
        let d =
            u32::from_be_bytes([0, *k.first()?, *k.get(1)?, *k.get(2)?]).checked_sub(0x80_0000)?;
        if k.get(3) != Some(&0x80) {
            return None;
        }
        let int = usize::from(*k.get(4)?);
        let digits: Vec<u32> = k[5..]
            .iter()
            .flat_map(|b| [b >> 4, b & 15])
            .take_while(|&x| x != 0)
            .map(|x| u32::from(x) - 1)
            .collect();
        let num = |ds: &[u32]| {
            ds.iter()
                .fold(0u32, |a, x| a.saturating_mul(10).saturating_add(*x))
        };
        let (i, f) = digits.split_at(int.min(digits.len()));
        let f = &f[..f.len().min(6)];
        Some(Self {
            year: u16::try_from(d >> 10).ok()?,
            month: ((d >> 6) & 15) as u8,
            day: (d & 63) as u8,
            seconds: num(i).saturating_mul(10u32.pow(int.saturating_sub(i.len()) as u32)),
            micros: num(f) * 10u32.pow(6 - f.len() as u32),
        })
    }
}

/// One account record (§2.6).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    /// *n* of `17/01/05/<n>`; the order is the *Priorité* column.
    pub id: u32,
    /// Key `10`.
    pub name: String,
    /// Key `06`: `01`, salt (10), hash (20), tail.
    pub verifier: Vec<u8>,
    /// Key `0B`: 1 [Accès intégral], 2 [Saisie de données uniquement],
    /// 3 [Accès en lecture seule].
    pub privilege_set: u32,
    /// Key `03`, empty when absent.
    pub description: String,
    /// Key `0A`.
    pub set_time: Option<SetTime>,
}

impl Account {
    pub fn is_guest(&self) -> bool {
        self.id == GUEST
    }

    fn flags(&self) -> u32 {
        self.set_time.map_or(0, |t| t.micros)
    }

    pub fn active(&self) -> bool {
        self.flags() & INACTIVE == 0
    }

    pub fn change_required(&self) -> bool {
        self.flags() & CHANGE_REQUIRED != 0
    }
}

/// The accounts of `file`, in number order.
pub fn read_accounts(file: &[u8]) -> Result<Vec<Account>, FileError> {
    let base: Vec<Key> = CATALOGUE.iter().map(|&b| vec![b]).collect();
    Ok(accounts_in(&items_under(file, &base)?))
}

fn accounts_in(m: &Items) -> Vec<Account> {
    let e: Vec<Key> = [CATALOGUE[0], CATALOGUE[1], ENTRIES]
        .iter()
        .map(|&b| vec![b])
        .collect();
    let mut ids: Vec<(u32, Key)> = m
        .keys()
        .filter(|k| k.full.len() > e.len() && k.full.starts_with(&e))
        .filter_map(|k| Some((parse_key_number(&k.full[e.len()])?, k.full[e.len()].clone())))
        .collect();
    ids.dedup();
    ids.into_iter()
        .map(|(id, key)| {
            let at = |k: u8| [e.clone(), vec![key.clone(), vec![k]]].concat();
            let value = |k: u8| get(m, at(k)).cloned();
            Account {
                id,
                name: get_text(m, &at(NAME)).unwrap_or_default(),
                verifier: value(VERIFIER).unwrap_or_default(),
                privilege_set: value(PRIVILEGE_SET)
                    .and_then(|v| {
                        let (&n, rest) = v.split_first()?;
                        let b = rest.get(..usize::from(n))?;
                        Some(b.iter().fold(0u32, |a, x| a << 8 | u32::from(*x)))
                    })
                    .unwrap_or(0),
                description: get_text(m, &at(DESCRIPTION)).unwrap_or_default(),
                set_time: value(SET_TIME).and_then(|v| SetTime::decode(&v)),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- checking

/// P (§2.5): `password` in NFD ([`nfd`]), UTF-16BE, XORed with [`MASK`].
pub fn password_bytes(password: &str) -> Vec<u8> {
    nfd(password)
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .enumerate()
        .map(|(i, b)| b ^ MASK[i % MASK.len()])
        .collect()
}

/// The 20-byte hash of `password` with `salt` (§2.5).
pub fn password_hash(password: &str, salt: &[u8]) -> Vec<u8> {
    pbkdf2_sha1(&password_bytes(password), salt, 1, 20)
}

/// Whether `password` matches the verifier `v` (`01` + salt + hash + tail).
pub fn check_verifier(v: &[u8], password: &str) -> bool {
    match (v.first(), v.get(1..11), v.get(11..31)) {
        (Some(1), Some(salt), Some(hash)) => password_hash(password, salt) == hash,
        _ => false,
    }
}

/// Whether `password` is `account`'s password (§2.5). Exact: case and
/// trailing spaces count; the empty password is a password.
pub fn verify(account: &Account, password: &str) -> bool {
    check_verifier(&account.verifier, password)
}

/// The account named `name`, ignoring case, not trimmed (§2.8). The guest
/// account is not looked up by name (its button logs it in).
pub fn find<'a>(accounts: &'a [Account], name: &str) -> Option<&'a Account> {
    let n = name.to_lowercase();
    accounts
        .iter()
        .find(|a| !a.is_guest() && a.name.to_lowercase() == n)
}

/// Why a login is refused. Both show [`REFUSED`] (🔸 the inactive
/// account's message was not observed, §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No such account, or the wrong password.
    Invalid,
    /// The account is inactive (checked before the password, §2.8).
    Inactive,
}

/// §2.8: look up, refuse an inactive account, check the password. The
/// caller then asks for the forced change when
/// [`Account::change_required`].
pub fn login<'a>(
    accounts: &'a [Account],
    name: &str,
    password: &str,
) -> Result<&'a Account, Refusal> {
    let a = find(accounts, name).ok_or(Refusal::Invalid)?;
    if !a.active() {
        return Err(Refusal::Inactive);
    }
    if !verify(a, password) {
        return Err(Refusal::Invalid);
    }
    Ok(a)
}

/// What the forced change dialog does with its input (§2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeRefusal {
    /// [`REFUSED`], then back to the login dialog.
    WrongOld,
    /// [`SAME_PASSWORD`], then back to the login dialog.
    Same,
    /// [`MISMATCH`]; the change dialog stays.
    Mismatch,
}

impl ChangeRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::WrongOld => REFUSED,
            Self::Same => SAME_PASSWORD,
            Self::Mismatch => MISMATCH,
        }
    }

    /// Whether the dialog goes back to the login dialog.
    pub fn back_to_login(self) -> bool {
        self != Self::Mismatch
    }
}

/// §2.4's checks, in the table's order. `Ok` means the new password is
/// accepted (an empty one too); writing it is not supported (§2.7).
pub fn check_change(
    account: &Account,
    old: &str,
    new: &str,
    confirm: &str,
) -> Result<(), ChangeRefusal> {
    if !verify(account, old) {
        return Err(ChangeRefusal::WrongOld);
    }
    if new == old {
        return Err(ChangeRefusal::Same);
    }
    if new != confirm {
        return Err(ChangeRefusal::Mismatch);
    }
    Ok(())
}

// ---------------------------------------------------------------- NFD

/// Precomposed letters of U+00C0–U+017F by combining mark: the letters,
/// then their bases (UAX #15 canonical decompositions).
const DECOMPOSITIONS: &[(char, &str, &str)] = &[
    ('\u{300}', "ÀÈÌÒÙàèìòù", "AEIOUaeiou"),
    (
        '\u{301}',
        "ÁÉÍÓÚÝáéíóúýĆćĹĺŃńŔŕŚśŹź",
        "AEIOUYaeiouyCcLlNnRrSsZz",
    ),
    (
        '\u{302}',
        "ÂÊÎÔÛâêîôûĈĉĜĝĤĥĴĵŜŝŴŵŶŷ",
        "AEIOUaeiouCcGgHhJjSsWwYy",
    ),
    ('\u{303}', "ÃÑÕãñõĨĩŨũ", "ANOanoIiUu"),
    ('\u{304}', "ĀāĒēĪīŌōŪū", "AaEeIiOoUu"),
    ('\u{306}', "ĂăĔĕĞğĬĭŎŏŬŭ", "AaEeGgIiOoUu"),
    ('\u{307}', "ĊċĖėĠġİŻż", "CcEeGgIZz"),
    ('\u{308}', "ÄËÏÖÜäëïöüÿŸ", "AEIOUaeiouyY"),
    ('\u{30a}', "ÅåŮů", "AaUu"),
    ('\u{30b}', "ŐőŰű", "OoUu"),
    ('\u{30c}', "ČčĎďĚěĽľŇňŘřŠšŤťŽž", "CcDdEeLlNnRrSsTtZz"),
    ('\u{327}', "ÇçĢģĶķĻļŅņŖŗŞşŢţ", "CcGgKkLlNnRrSsTt"),
    ('\u{328}', "ĄąĘęĮįŲų", "AaEeIiUu"),
];

/// NFD of `s`, for U+00C0–U+017F only (see the module's limits).
/// ponytail: a 161-letter table; a full UAX #15 normaliser if non-Latin
/// passwords need it here (the app passes NFD text already).
pub fn nfd(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        let d = DECOMPOSITIONS.iter().find_map(|(mark, letters, bases)| {
            let i = letters.chars().position(|l| l == c)?;
            Some((bases.chars().nth(i)?, *mark))
        });
        match d {
            Some((base, mark)) => out.extend([base, mark]),
            None => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------- SHA-1, HMAC, PBKDF2

/// SHA-1 (FIPS 180-4), cal01's.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut out = [0; 20];
    if let Some(d) = cal01::digest("sha1", data) {
        out.copy_from_slice(&d[..20]);
    }
    out
}

/// HMAC-SHA1 (RFC 2104), 64-byte blocks.
pub fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..20].copy_from_slice(&sha1(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let pad = |x: u8| k.iter().map(|b| b ^ x).collect::<Vec<u8>>();
    let inner = sha1(&[pad(0x36), data.to_vec()].concat());
    sha1(&[pad(0x5C), inner.to_vec()].concat())
}

/// PBKDF2 with HMAC-SHA1 (RFC 8018 §5.2): `len` bytes.
pub fn pbkdf2_sha1(password: &[u8], salt: &[u8], iterations: u32, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 20);
    let mut block = 1u32;
    while out.len() < len {
        let mut u = hmac_sha1(password, &[salt, &block.to_be_bytes()].concat());
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha1(password, &u);
            t.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
        }
        out.extend(t);
        block += 1;
    }
    out.truncate(len);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::tables::set_text;
    use crate::tree::ItemKey;

    /// §2.6: an account record as items (account 3, `k1`, T03, set 3).
    #[test]
    fn reads_a_record() {
        let at = |k: u8| vec![vec![0x17], vec![0x01], vec![ENTRIES], vec![3], vec![k]];
        let mut m = Items::new();
        set_text(&mut m, &at(NAME), "k1").unwrap();
        set_text(&mut m, &at(DESCRIPTION), "test").unwrap();
        let v = |k: u8, v: &[u8]| (ItemKey::value(at(k)), v.to_vec());
        m.extend([
            v(PRIVILEGE_SET, &[1, 3]),
            v(
                SET_TIME,
                &[
                    0x0B, 0x9F, 0xAB, 0x06, 0x80, 0x05, 0x95, 0x65, 0x93, 0x73, 0x25, 0x50,
                ],
            ),
            v(VERIFIER, &[1, 2, 3]),
        ]);
        let a = accounts_in(&m);
        assert_eq!(a.len(), 1);
        let a = &a[0];
        assert_eq!(
            (a.id, a.name.as_str(), a.description.as_str()),
            (3, "k1", "test")
        );
        assert_eq!(
            (a.privilege_set, a.verifier.as_slice()),
            (3, &[1u8, 2, 3][..])
        );
        assert!(a.active() && a.change_required() && !a.is_guest());
    }
}
