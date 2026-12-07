//! SEC-03 v1.0: encryption at rest (EAR).
//!
//! - [`is_encrypted`], [`read_header`]: page 0 stays in clear; `HBAMe`
//!   (0x13 = `65`), the cipher type at 0x30, the hint (UTF-16LE) at 0x32,
//!   the salt at 0xFA, the verifier at 0x10A, the shared ID at 0x12A
//!   (§2.3).
//! - [`Encryption`]: the header fields and the keys derived from the
//!   passphrase (§2.4): [`Encryption::open`] checks the passphrase against
//!   the verifier, [`Encryption::new`] draws a new salt.
//! - [`decrypt`] gives the plain image; [`encrypt`] the file on disk
//!   (§2.5, §2.6).
//!
//! The plain image is what the rest of fmstore reads: page 0 with
//! `HBAM7` and the EAR fields (0x30 … 0x1FF) zeroed; each page its 4 064
//! decrypted bytes, 32 zero bytes, and its free-bytes field (STO-02 0x0E)
//! counted against the plain 4 076-byte data area (+32). [`encrypt`] does
//! the reverse, and first lays the tree out again with at most 4 044 data
//! bytes per page when a page holds more.
//!
//! Choices where the spec is silent, each marked "chosen":
//! - the passphrase is put in NFD ([`passphrase_bytes`])
//!   before UTF-16LE (🔸 §4; files from FileMaker Server's developer tool
//!   need it: `TeSt Clé` typed precomposed opens one);
//! - only cipher type `02` with byte 0x31 = `01` is read and written
//!   (🔸 `01` and other 0x31 values are refused);
//! - saving keeps the salt and keys of the opened file: only the IVs are
//!   new (FileMaker rewrites pages the same way, §2.5);
//! - a hint over 99 code units (it must end with a 0 unit in its 200
//!   bytes) or a shared ID over 106 (up to 0x1FF; 🔸 maximum length) is
//!   refused.

use std::fmt;

use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::NoPadding};
use hmac::{KeyInit, Mac};

use crate::header::PAGE_SIZE;
use crate::pages::DATA_LEN;
use crate::tree::{Item, scan_items};
use crate::update::Layout;

/// The signature byte (STO-01): `37` plain, `65` encrypted.
pub const SIGNATURE: usize = 0x13;
pub const PLAIN: u8 = 0x37;
pub const ENCRYPTED: u8 = 0x65;
/// The cipher type: `02` = AES-256.
pub const CIPHER: usize = 0x30;
pub const AES_256: u8 = 0x02;
const BYTE_31: usize = 0x31;
/// Byte 0x31 as seen (🔸 meaning; taken as the key derivation).
const PBKDF2_SHA1: u8 = 0x01;
const HINT: usize = 0x32;
const HINT_LEN: usize = 200;
const SALT: usize = 0xFA;
const VERIFIER: usize = 0x10A;
const SHARED_ID: usize = 0x12A;
/// The longest hint and shared ID, in UTF-16 code units (chosen).
const HINT_UNITS: usize = HINT_LEN / 2 - 1;
const SHARED_ID_UNITS: usize = (FIELDS_END - SHARED_ID) / 2 - 1;
/// End of the EAR fields: zeroed in the plain image.
const FIELDS_END: usize = 0x200;

/// PBKDF2 iterations of the verifier and of the keys (§2.4).
pub const VERIFIER_ROUNDS: u32 = 20_000;
pub const KEY_ROUNDS: u32 = 18_000;
/// Encrypted bytes of a page, then the IV and the check (§2.5).
pub const CIPHER_LEN: usize = 4064;
const IV_AT: usize = CIPHER_LEN;
const CHECK_AT: usize = CIPHER_LEN + 16;
/// The data area of a plain page in an encrypted file: 4 044 bytes.
pub const EAR_DATA_LEN: usize = DATA_LEN - 32;
const FREE: usize = 0x0E;

/// Why an encrypted file could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EarError {
    /// Byte 0x13 is not `65`.
    NotEncrypted,
    /// A cipher type other than `02` (🔸 `01`) or byte 0x31 not `01`.
    Unsupported { cipher: u8, byte_31: u8 },
    /// A hint or shared ID too long for the header.
    TooLong(String),
    /// The verifier does not match (§2.2: no alert, the field is emptied).
    WrongPassphrase,
    /// A page whose check does not match (§2.2: the damaged-file refusal).
    Damaged { page: u32 },
    /// The file is shorter than page 0.
    Short,
    /// The tree could not be laid out in 4 044-byte pages.
    Layout(String),
    /// No random bytes from the system.
    Random,
}

impl fmt::Display for EarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEncrypted => write!(f, "the file is not encrypted"),
            Self::Unsupported { cipher, byte_31 } => write!(
                f,
                "unsupported encryption (cipher {cipher:02X}, key derivation {byte_31:02X})"
            ),
            Self::TooLong(s) => write!(f, "too long for the header: {s}"),
            Self::WrongPassphrase => write!(f, "wrong encryption password"),
            Self::Damaged { page } => write!(f, "page {page} is damaged"),
            Self::Short => write!(f, "the file is too short"),
            Self::Layout(e) => write!(f, "cannot lay out the encrypted pages: {e}"),
            Self::Random => write!(f, "no random bytes"),
        }
    }
}

impl std::error::Error for EarError {}

/// Byte 0x13 is `65` (§2.6 reader step 1).
pub fn is_encrypted(file: &[u8]) -> bool {
    file.get(SIGNATURE) == Some(&ENCRYPTED)
}

/// The header fields of an encrypted file (§2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarHeader {
    pub cipher: u8,
    pub byte_31: u8,
    pub hint: String,
    pub salt: [u8; 16],
    pub verifier: [u8; 32],
    pub shared_id: String,
}

/// UTF-16LE up to the first 0 code unit.
fn utf16le_z(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// UTF-16LE of `s` when it has at most `max` code units.
fn utf16le(s: &str, max: usize) -> Result<Vec<u8>, EarError> {
    if s.encode_utf16().count() > max {
        return Err(EarError::TooLong(s.to_string()));
    }
    Ok(s.encode_utf16().flat_map(u16::to_le_bytes).collect())
}

/// The header of an encrypted file; `None` when the file is not one.
pub fn read_header(file: &[u8]) -> Option<EarHeader> {
    if !is_encrypted(file) || file.len() < FIELDS_END {
        return None;
    }
    Some(EarHeader {
        cipher: file[CIPHER],
        byte_31: file[BYTE_31],
        hint: utf16le_z(&file[HINT..HINT + HINT_LEN]),
        salt: file[SALT..SALT + 16].try_into().ok()?,
        verifier: file[VERIFIER..VERIFIER + 32].try_into().ok()?,
        shared_id: utf16le_z(&file[SHARED_ID..FIELDS_END]),
    })
}

/// The hint of an encrypted file (shown after the 3rd wrong passphrase);
/// `None` when it is empty.
pub fn hint(file: &[u8]) -> Option<String> {
    read_header(file).map(|h| h.hint).filter(|h| !h.is_empty())
}

/// W: the passphrase in NFD (chosen), UTF-16LE. fmstore's
/// [`crate::accounts::nfd`] covers Latin letters; a caller with a full
/// normaliser passes NFD text, which this leaves as it is.
pub fn passphrase_bytes(passphrase: &str) -> Vec<u8> {
    crate::accounts::nfd(passphrase)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// The verifier: PBKDF2-HMAC-SHA1(W, S, 20 000, 32 bytes).
pub fn verifier(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(
        &passphrase_bytes(passphrase),
        salt,
        VERIFIER_ROUNDS,
        &mut out,
    );
    out
}

/// The page key Kp and the check key Km.
#[derive(Clone, PartialEq, Eq)]
pub struct Keys {
    pub page: [u8; 32],
    pub check: [u8; 32],
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keys(..)")
    }
}

/// K = PBKDF2-HMAC-SHA1(W, S, 18 000, 74 bytes); Kp = K[0..32],
/// Km = K[37..69].
pub fn keys(passphrase: &str, salt: &[u8]) -> Keys {
    let mut k = [0; 74];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(&passphrase_bytes(passphrase), salt, KEY_ROUNDS, &mut k);
    let mut page = [0; 32];
    let mut check = [0; 32];
    page.copy_from_slice(&k[..32]);
    check.copy_from_slice(&k[37..69]);
    Keys { page, check }
}

/// The check of a page: the first 16 bytes of HMAC-SHA256(Km, ciphertext
/// ‖ IV).
pub fn page_check(keys: &Keys, cipher_and_iv: &[u8]) -> [u8; 16] {
    let mut out = [0; 16];
    if let Ok(mut m) = <hmac::Hmac<sha2::Sha256> as KeyInit>::new_from_slice(&keys.check) {
        m.update(cipher_and_iv);
        out.copy_from_slice(&m.finalize().into_bytes()[..16]);
    }
    out
}

/// Decrypts one 4 096-byte encrypted page: its 4 064 plain bytes, or
/// `None` when the check does not match.
pub fn decrypt_page(keys: &Keys, page: &[u8]) -> Option<Vec<u8>> {
    let page = page.get(..PAGE_SIZE)?;
    if page_check(keys, &page[..CHECK_AT]) != page[CHECK_AT..] {
        return None;
    }
    let mut buf = page[..CIPHER_LEN].to_vec();
    cbc::Decryptor::<aes::Aes256>::new_from_slices(&keys.page, &page[IV_AT..CHECK_AT])
        .ok()?
        .decrypt_padded::<NoPadding>(&mut buf)
        .ok()?;
    Some(buf)
}

/// Encrypts the first 4 064 bytes of `plain` with `iv`: the 4 096-byte
/// page (ciphertext, IV, check).
pub fn encrypt_page(keys: &Keys, plain: &[u8], iv: &[u8; 16]) -> Option<Vec<u8>> {
    let mut buf = plain.get(..CIPHER_LEN)?.to_vec();
    cbc::Encryptor::<aes::Aes256>::new_from_slices(&keys.page, iv)
        .ok()?
        .encrypt_padded::<NoPadding>(&mut buf, CIPHER_LEN)
        .ok()?;
    buf.extend_from_slice(iv);
    let check = page_check(keys, &buf);
    buf.extend_from_slice(&check);
    Some(buf)
}

/// An encrypted file's settings: its header fields and keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encryption {
    pub hint: String,
    pub shared_id: String,
    pub salt: [u8; 16],
    pub verifier: [u8; 32],
    pub keys: Keys,
    /// Byte 0x31, kept as read (`01` when new; 🔸 meaning).
    pub byte_31: u8,
}

impl Encryption {
    /// A new encryption: a random salt, its verifier and keys (§2.6
    /// writer).
    pub fn new(passphrase: &str, hint: &str, shared_id: &str) -> Result<Self, EarError> {
        utf16le(hint, HINT_UNITS)?;
        utf16le(shared_id, SHARED_ID_UNITS)?;
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).map_err(|_| EarError::Random)?;
        Ok(Self {
            hint: hint.to_string(),
            shared_id: shared_id.to_string(),
            salt,
            verifier: verifier(passphrase, &salt),
            keys: keys(passphrase, &salt),
            byte_31: 0x01,
        })
    }

    /// The settings of encrypted `file` for `passphrase`, checked against
    /// the verifier (§2.6 reader steps 1–2).
    pub fn open(file: &[u8], passphrase: &str) -> Result<Self, EarError> {
        let h = read_header(file).ok_or(if file.len() < FIELDS_END {
            EarError::Short
        } else {
            EarError::NotEncrypted
        })?;
        if h.cipher != AES_256 || h.byte_31 != PBKDF2_SHA1 {
            return Err(EarError::Unsupported {
                cipher: h.cipher,
                byte_31: h.byte_31,
            });
        }
        if verifier(passphrase, &h.salt) != h.verifier {
            return Err(EarError::WrongPassphrase);
        }
        Ok(Self {
            hint: h.hint,
            shared_id: h.shared_id,
            salt: h.salt,
            verifier: h.verifier,
            keys: keys(passphrase, &h.salt),
            byte_31: h.byte_31,
        })
    }

    /// True when `passphrase` is this file's.
    pub fn accepts(&self, passphrase: &str) -> bool {
        verifier(passphrase, &self.salt) == self.verifier
    }

    /// Page 0 of the encrypted file from a plain page 0.
    fn header_page(&self, plain0: &[u8]) -> Result<Vec<u8>, EarError> {
        let mut p = plain0.to_vec();
        p[CIPHER..FIELDS_END].fill(0);
        p[SIGNATURE] = ENCRYPTED;
        p[CIPHER] = AES_256;
        p[BYTE_31] = self.byte_31;
        let h = utf16le(&self.hint, HINT_UNITS)?;
        p[HINT..HINT + h.len()].copy_from_slice(&h);
        p[SALT..SALT + 16].copy_from_slice(&self.salt);
        p[VERIFIER..VERIFIER + 32].copy_from_slice(&self.verifier);
        let s = utf16le(&self.shared_id, SHARED_ID_UNITS)?;
        p[SHARED_ID..SHARED_ID + s.len()].copy_from_slice(&s);
        Ok(p)
    }
}

/// The plain image of encrypted `file` (§2.6 reader step 3): every page
/// checked, then decrypted with its stored IV. Bytes after the last full
/// page are dropped.
pub fn decrypt(file: &[u8], enc: &Encryption) -> Result<Vec<u8>, EarError> {
    let page0 = file.get(..PAGE_SIZE).ok_or(EarError::Short)?;
    let n = file.len() / PAGE_SIZE;
    let mut out = Vec::with_capacity(n * PAGE_SIZE);
    out.extend_from_slice(page0);
    out[SIGNATURE] = PLAIN;
    out[CIPHER..FIELDS_END].fill(0);
    for (i, page) in file[PAGE_SIZE..n * PAGE_SIZE]
        .as_chunks::<PAGE_SIZE>()
        .0
        .iter()
        .enumerate()
    {
        let number = i as u32 + 1;
        let mut plain = decrypt_page(&enc.keys, page).ok_or(EarError::Damaged { page: number })?;
        let free = u16::from_be_bytes([plain[FREE], plain[FREE + 1]]);
        plain[FREE..FREE + 2].copy_from_slice(&free.saturating_add(32).to_be_bytes());
        plain.resize(PAGE_SIZE, 0);
        out.extend_from_slice(&plain);
    }
    Ok(out)
}

/// The free-bytes field of every page of a plain image.
fn frees(plain: &[u8]) -> impl Iterator<Item = u16> + '_ {
    plain
        .get(PAGE_SIZE..)
        .unwrap_or_default()
        .as_chunks::<PAGE_SIZE>()
        .0
        .iter()
        .map(|p| u16::from_be_bytes([p[FREE], p[FREE + 1]]))
}

/// `plain` laid out again with at most 4 044 data bytes per page (§2.5:
/// an encrypted copy can need more pages), page 0 kept.
pub fn relayout(plain: &[u8]) -> Result<Vec<u8>, EarError> {
    let err = |e: &dyn fmt::Debug| EarError::Layout(format!("{e:?}"));
    let header = crate::header::Header::from_page(plain.get(..PAGE_SIZE).ok_or(EarError::Short)?)
        .map_err(|e| err(&e))?;
    let items: Vec<Item> = scan_items(plain).map_err(|e| err(&e))?;
    let layout = Layout {
        leaf: EAR_DATA_LEN,
        index: EAR_DATA_LEN,
    };
    crate::tree::build_items(header, &items, layout).map_err(|e| err(&e))
}

/// The file on disk for plain image `plain` (§2.6 writer): page 0 with
/// the EAR fields; each page with a fresh random IV, encrypted, then the
/// IV and the check. The tree is laid out again first when a page holds
/// more than 4 044 data bytes.
pub fn encrypt(plain: &[u8], enc: &Encryption) -> Result<Vec<u8>, EarError> {
    let relaid;
    let plain = if frees(plain).any(|f| f < 32) {
        relaid = relayout(plain)?;
        &relaid[..]
    } else {
        plain
    };
    let page0 = plain.get(..PAGE_SIZE).ok_or(EarError::Short)?;
    let n = plain.len() / PAGE_SIZE;
    let mut ivs = vec![0u8; n * 16];
    getrandom::fill(&mut ivs).map_err(|_| EarError::Random)?;
    let mut out = enc.header_page(page0)?;
    out.reserve(n * PAGE_SIZE);
    for (i, page) in plain[PAGE_SIZE..n * PAGE_SIZE]
        .as_chunks::<PAGE_SIZE>()
        .0
        .iter()
        .enumerate()
    {
        let mut p = page[..CIPHER_LEN].to_vec();
        let free = u16::from_be_bytes([p[FREE], p[FREE + 1]])
            .checked_sub(32)
            .ok_or_else(|| EarError::Layout(format!("page {} is too full", i + 1)))?;
        p[FREE..FREE + 2].copy_from_slice(&free.to_be_bytes());
        let iv: [u8; 16] = ivs[(i + 1) * 16..(i + 2) * 16]
            .try_into()
            .map_err(|_| EarError::Random)?;
        out.extend(encrypt_page(&enc.keys, &p, &iv).ok_or(EarError::Short)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    const S: &str = "BCEA88B7E8E96440BD1B0F00AD4572B0";

    /// E01–E02: the verifier of `ear-test-1`.
    #[test]
    fn verifier_vector() {
        assert_eq!(
            verifier("ear-test-1", &hex(S)).to_vec(),
            hex("139C45A9E4CE5503FE2289EDC1D5821738EFFB09C7BB9CCBC01DBFB55CCC5132")
        );
    }

    /// E03: K, Kp and Km.
    #[test]
    fn key_vector() {
        let k = hex(concat!(
            "C65DF9534C4F01127911473072E86E17AA5FCB524D3F055A2CC36AF92C2938C0",
            "E474B60E3A",
            "1FBB0D0302B648032C83FAD5207297E08FEBAA712AAC2B9D7E36612FFC223305",
            "4B6CA8EBFF"
        ));
        let keys = keys("ear-test-1", &hex(S));
        assert_eq!(keys.page.to_vec(), k[..32]);
        assert_eq!(keys.check.to_vec(), k[37..69]);
    }

    /// A page round trip; a flipped ciphertext byte fails the check (E08).
    #[test]
    fn page_round_trip() {
        let keys = keys("p", b"0123456789abcdef");
        let plain: Vec<u8> = (0..CIPHER_LEN).map(|i| i as u8).collect();
        let iv = [7u8; 16];
        let mut page = encrypt_page(&keys, &plain, &iv).unwrap();
        assert_eq!(page.len(), PAGE_SIZE);
        assert_eq!(page[IV_AT..CHECK_AT], iv);
        assert_eq!(decrypt_page(&keys, &page).unwrap(), plain);
        page[10] ^= 1;
        assert!(decrypt_page(&keys, &page).is_none());
    }

    /// The header fields written and read back (§2.3, E09's layout).
    #[test]
    fn header_fields() {
        let enc = Encryption {
            hint: "abcdefghijklmnopqrstuvwxyz0123".into(),
            shared_id: "SID-LONG-ABCDEFGHIJ".into(),
            salt: [3; 16],
            verifier: [4; 32],
            keys: keys("x", &[3; 16]),
            byte_31: 1,
        };
        let p = enc.header_page(&[0u8; PAGE_SIZE]).unwrap();
        assert_eq!(p[SIGNATURE], ENCRYPTED);
        assert_eq!(p[0x30..0x32], [2, 1]);
        let h = read_header(&p).unwrap();
        assert_eq!(h.hint, enc.hint);
        assert_eq!(h.shared_id, enc.shared_id);
        assert_eq!((h.salt, h.verifier), (enc.salt, enc.verifier));
    }
}
