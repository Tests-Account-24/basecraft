//! SCH-03 v1.1: field options, definition words W1–W11.
//!
//! The 26-byte definition is 13 big-endian words W0 … W12 (§1). W0 is the
//! kind and type, W12 the repetitions (SCH-02 bytes 24–25, the same
//! bytes: [`crate::fields::Definition::repetitions`]); [`Options`] holds
//! W1–W11 = bytes 2–23. Every accessor reads, and every builder changes,
//! only its own bits: the other bits and words (W2, W6, W8, W10, W4 bits
//! `0008` / `0004`, unknown W1 / W3 codes) round-trip unchanged.
//!
//! Not evaluated here (CAL): the auto-enter calculation (W5 `0008`, the
//! formula `05` is CAL-42) and validation (W7, W11, keys `21` / `22`).

use crate::index::Lang;

/// W1 when W5 bit [`Options::auto_value`] is set (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AutoValue {
    CreationDate = 0,
    CreationTime = 1,
    CreationTimestamp = 2,
    /// *Nom*: the user name.
    CreationName = 3,
    CreationAccount = 4,
    ModificationDate = 5,
    /// 🔸 Presumed (§4).
    ModificationTime = 6,
    ModificationTimestamp = 7,
    /// 🔸 Presumed (§4).
    ModificationName = 8,
    ModificationAccount = 9,
}

impl AutoValue {
    pub const ALL: [Self; 10] = [
        Self::CreationDate,
        Self::CreationTime,
        Self::CreationTimestamp,
        Self::CreationName,
        Self::CreationAccount,
        Self::ModificationDate,
        Self::ModificationTime,
        Self::ModificationTimestamp,
        Self::ModificationName,
        Self::ModificationAccount,
    ];

    pub fn from_code(w1: u16) -> Option<Self> {
        Self::ALL.get(usize::from(w1)).copied()
    }

    pub fn code(self) -> u16 {
        self as u16
    }

    /// A modification value (set at creation and at every commit).
    pub fn on_modification(self) -> bool {
        self.code() >= 5
    }

    /// 🔸 Codes 6 and 8 were not observed.
    pub fn presumed(self) -> bool {
        matches!(self, Self::ModificationTime | Self::ModificationName)
    }
}

/// W3 (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IndexLang {
    Known(Lang),
    /// 🔸 One of the ~57 languages not observed; the raw code.
    Other(u16),
}

const LANG_CODES: [(Lang, u16); 6] = [
    (Lang::Unicode, 0x0002),
    (Lang::Default, 0x0003),
    (Lang::English, 0x0015),
    (Lang::French, 0x0018),
    (Lang::German, 0x0019),
    (Lang::Swedish, 0x0029),
];

impl IndexLang {
    pub fn from_code(w3: u16) -> Self {
        LANG_CODES
            .iter()
            .find(|(_, c)| *c == w3)
            .map_or(Self::Other(w3), |(l, _)| Self::Known(*l))
    }

    pub fn code(self) -> u16 {
        match self {
            Self::Known(l) => LANG_CODES
                .iter()
                .find(|(k, _)| *k == l)
                .map_or(0, |(_, c)| *c),
            Self::Other(c) => c,
        }
    }

    pub fn lang(self) -> Option<Lang> {
        match self {
            Self::Known(l) => Some(l),
            Self::Other(_) => None,
        }
    }
}

/// W4 `8000` | `2000`: an index of either kind.
const INDEXES: u16 = 0x8000 | 0x2000;
/// W5 bits that are auto-enter options (§2.2 `0C`, the `0E/FFF0` lists).
pub const AUTO_ANY: u16 = 0x0001 | 0x0002 | 0x0004 | 0x0008 | 0x0010 | 0x0200;
/// W5 bits that give a value when a record is created (`FF00`, §2.3).
pub const AUTO_AT_CREATE: u16 = 0x0001 | 0x0002 | 0x0004 | 0x0008 | 0x0010;

/// Definition bytes 2–23 as words W1–W11 (`self.0[0]` = W1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Options(pub [u16; 11]);

macro_rules! flags {
    ($($(#[$m:meta])* $get:ident / $set:ident: $w:literal & $mask:literal;)*) => {
        impl Options {$(
            $(#[$m])*
            pub fn $get(&self) -> bool {
                self.word($w) & $mask != 0
            }
            #[doc = concat!("Sets or clears the bit of [`Options::", stringify!($get), "`].")]
            pub fn $set(mut self, on: bool) -> Self {
                self.set_bits($w, $mask, on);
                self
            }
        )*}
    };
}

flags! {
    /// W4 `0001`: global storage.
    global / with_global: 4 & 0x0001;
    /// W4 `0002`: a calculation's result is not stored.
    unstored / with_unstored: 4 & 0x0002;
    /// W4 `8000`: a value index exists (*Minimal*; v1.1, REC-03b).
    value_index / with_value_index: 4 & 0x8000;
    /// W4 `2000`: a word index exists (with `8000`: *Toutes*).
    word_index / with_word_index: 4 & 0x2000;
    /// W4 `4000`: *Indexation automatique si nécessaire* off.
    auto_index_off / with_auto_index_off: 4 & 0x4000;
    /// W5 `0001`: creation / modification value, W1 says which
    /// ([`Options::auto_value`]).
    auto_value_on / with_auto_value_on: 5 & 0x0001;
    /// W5 `0002`: serial number at creation.
    serial_on_create / with_serial_on_create: 5 & 0x0002;
    /// W5 `0200`: serial number at commit.
    serial_on_commit / with_serial_on_commit: 5 & 0x0200;
    /// W5 `0004`: data (key `0D`).
    auto_data / with_auto_data: 5 & 0x0004;
    /// W5 `0008`: calculated value (formula `05`, CAL-42; not evaluated).
    auto_calc / with_auto_calc: 5 & 0x0008;
    /// W5 `0080`: the calculated value replaces an existing value.
    calc_replaces / with_calc_replaces: 5 & 0x0080;
    /// W5 `0010`: value from the last visited record (not applied).
    last_visited / with_last_visited: 5 & 0x0010;
    /// W5 `0100`: *Entrées auto. non modifiables lors de la saisie*.
    prohibit_modification / with_prohibit_modification: 5 & 0x0100;
    /// W5 `0020`, calculations: *Ne pas évaluer si toutes les rubriques
    /// référencées sont vides*.
    skip_if_refs_empty / with_skip_if_refs_empty: 5 & 0x0020;
    /// W7 `0008`.
    not_empty / with_not_empty: 7 & 0x0008;
    /// W7 `0010`.
    unique / with_unique: 7 & 0x0010;
    /// W7 `0020`.
    existing / with_existing: 7 & 0x0020;
    /// W7 `0040`: range in keys `21` / `22`.
    in_range / with_in_range: 7 & 0x0040;
    /// W7 `0200`: at most W11 characters.
    max_chars / with_max_chars: 7 & 0x0200;
    /// W7 `1000`: *Numérique uniquement*.
    numeric_only / with_numeric_only: 7 & 0x1000;
    /// W7 `2000`: *Année à 4 chiffres*.
    four_digit_year / with_four_digit_year: 7 & 0x2000;
    /// W7 `0400`: *Systématiquement* (clear: only on data entry).
    validate_always / with_validate_always: 7 & 0x0400;
    /// W7 `0004`: *Autoriser les modifications utilisateur* unchecked.
    no_override / with_no_override: 7 & 0x0004;
}

impl Options {
    /// A plain new field (§2.1): W3 = `0018` (Français), the rest zero.
    pub const PLAIN: Self = Self([0, 0, 0x0018, 0, 0, 0, 0, 0, 0, 0, 0]);

    pub fn from_bytes(b: &[u8; 22]) -> Self {
        let mut w = [0; 11];
        for (i, x) in w.iter_mut().enumerate() {
            *x = u16::from_be_bytes([b[2 * i], b[2 * i + 1]]);
        }
        Self(w)
    }

    pub fn bytes(&self) -> [u8; 22] {
        let mut b = [0; 22];
        for (i, w) in self.0.iter().enumerate() {
            b[2 * i..2 * i + 2].copy_from_slice(&w.to_be_bytes());
        }
        b
    }

    /// Word W`n`, 1 ≤ n ≤ 11.
    pub fn word(&self, n: usize) -> u16 {
        self.0[n - 1]
    }

    /// Sets bits `mask` of W`n`. Turning an auto-enter option on sets a
    /// zero W9 to 1 (chosen: O01–O08 have W9 `0001`, a plain field `0000`).
    fn set_bits(&mut self, n: usize, mask: u16, on: bool) {
        if on {
            self.0[n - 1] |= mask;
            if n == 5 && mask & AUTO_ANY != 0 && self.0[8] == 0 {
                self.0[8] = 1;
            }
        } else {
            self.0[n - 1] &= !mask;
        }
    }

    /// The creation / modification value, when W5 `0001` is set and W1 is
    /// a known code.
    pub fn auto_value(&self) -> Option<AutoValue> {
        if self.auto_value_on() {
            AutoValue::from_code(self.word(1))
        } else {
            None
        }
    }

    /// Sets W1 and W5 `0001`; `None` clears the bit and W1 (chosen).
    pub fn with_auto_value(mut self, v: Option<AutoValue>) -> Self {
        self.0[0] = v.map_or(0, AutoValue::code);
        self.with_auto_value_on(v.is_some())
    }

    pub fn index_lang(&self) -> IndexLang {
        IndexLang::from_code(self.word(3))
    }

    pub fn with_index_lang(mut self, l: IndexLang) -> Self {
        self.0[2] = l.code();
        self
    }

    /// A value or a word index exists (W4 & `A000`): `FieldType`'s
    /// *Indexed* (chosen: either kind).
    pub fn indexed(&self) -> bool {
        self.word(4) & INDEXES != 0
    }

    /// W9; 0 on a field that never had auto-enter.
    pub fn serial_increment(&self) -> u16 {
        self.word(9)
    }

    pub fn with_serial_increment(mut self, n: u16) -> Self {
        self.0[8] = n;
        self
    }

    /// W11.
    pub fn max_length(&self) -> u16 {
        self.word(11)
    }

    pub fn with_max_length(mut self, n: u16) -> Self {
        self.0[10] = n;
        self
    }

    /// Any auto-enter option ([`AUTO_ANY`]).
    pub fn has_auto_enter(&self) -> bool {
        self.word(5) & AUTO_ANY != 0
    }

    /// `FF00` = 1 (§2.3): a value when a record is created; modification
    /// values included (O06–O08).
    pub fn at_create(&self) -> bool {
        self.word(5) & AUTO_AT_CREATE != 0
    }

    /// `FF02` = 1 (§2.3): a modification value or a serial on commit.
    pub fn at_commit(&self) -> bool {
        self.serial_on_commit()
            || self.auto_value_on() && self.word(1) >= AutoValue::ModificationDate.code()
    }
}

/// The next serial value after `s` with increment `by` (W9; 0 counts as
/// 1). 🔸 SCH-03 gives the stored form only; chosen: the trailing digits
/// are a decimal number, increased and written with at least their width
/// (`A7` → `A8`, `A09` → `A10`, `99` → `100`); no trailing digit: unchanged.
pub fn next_serial(s: &str, by: u16) -> String {
    let digits = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (head, tail) = s.split_at(s.len() - digits);
    if tail.is_empty() {
        return s.to_string();
    }
    let mut n: Vec<u8> = tail.bytes().map(|b| b - b'0').collect();
    let mut carry = u32::from(by.max(1));
    for d in n.iter_mut().rev() {
        let v = u32::from(*d) + carry;
        *d = (v % 10) as u8;
        carry = v / 10;
    }
    let mut out = head.to_string();
    if carry > 0 {
        out.push_str(&carry.to_string());
    }
    out.extend(n.iter().map(|d| char::from(b'0' + d)));
    out
}
