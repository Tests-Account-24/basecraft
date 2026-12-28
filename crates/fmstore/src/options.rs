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
    /// A code REC-03c does not name; the raw code.
    Other(u16),
}

impl IndexLang {
    pub fn from_code(w3: u16) -> Self {
        Lang::from_w3(w3).map_or(Self::Other(w3), Self::Known)
    }

    pub fn code(self) -> u16 {
        match self {
            // `Catalog` has no code.
            Self::Known(l) => l.w3().unwrap_or(0),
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
    /// W5 `0010`: value from the last visited record (applied by
    /// the callers that know which record that is).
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

/// The next serial value after `s` with increment `by` (W9; 🔸 0, which
/// the dialog refuses, counts as 1): `SerialIncrement ( s ; by )` (REC-06
/// §2.2, CAL-10a §2.13). The last run of digits grows, keeping its width,
/// the text around it kept: `INV-0099` → `INV-0100`, `-3` + 2 → `-5` (the
/// `-` is text), `abc` → `abc1`. A number field keeps the text as typed.
pub fn next_serial(s: &str, by: impl Into<i64>) -> String {
    cal01::serial_increment(s, &cal02::Decimal::from_i64(by.into().max(1)))
}

/// The alert of the options dialog for an increment out of range (REC-06
/// §2.2).
pub const INCREMENT_ALERT: &str = "La valeur doit être comprise entre 1 et 32767 inclus.";

/// The serial increment typed in the options dialog, as W9 stores it: from
/// 1 to 32 767, a decimal truncated (`1,5` → 1); otherwise the dialog's
/// alert ([`INCREMENT_ALERT`]) and nothing stored (0 and −1 observed).
/// 🔸 The range is checked before truncation (`0,5` is refused).
pub fn serial_increment_input(typed: f64) -> Result<u16, &'static str> {
    match typed {
        x if (1.0..=32767.0).contains(&x) => Ok(x.trunc() as u16),
        _ => Err(INCREMENT_ALERT),
    }
}

/// Length of a summary field's options, key `09` of the field entry
/// (FND-06 §2.2).
pub const SUMMARY_LEN: usize = 30;

/// Byte 0 of key `09`: the summary operation (FND-06 §2.1). 🔸 `08` was
/// not met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SummaryOp {
    Total = 1,
    Average = 2,
    Count = 3,
    Minimum = 4,
    Maximum = 5,
    StdDev = 6,
    /// « Part dans le total de ».
    Fraction = 7,
    List = 9,
}

impl SummaryOp {
    pub const ALL: [Self; 8] = [
        Self::Total,
        Self::Average,
        Self::Count,
        Self::Minimum,
        Self::Maximum,
        Self::StdDev,
        Self::Fraction,
        Self::List,
    ];

    pub fn from_byte(b: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|o| *o as u8 == b)
    }

    /// The result type, definition byte 1: text for List, number otherwise.
    pub fn result_type(self) -> crate::fields::DataType {
        match self {
            Self::List => crate::fields::DataType::Text,
            _ => crate::fields::DataType::Number,
        }
    }
}

const RUNNING: u8 = 0x04;
const RESTART: u8 = 0x10;
const VARIANT: u8 = 0x01;
const INDIVIDUAL: u8 = 0x02;
/// `02 01 00 00`: no identifier (FND-06 §2.2).
const NONE_SLOT: [u8; 4] = [2, 1, 0, 0];
/// Key `09` of a new summary field: every slot empty, leftovers zero.
const SUMMARY_TEMPLATE: [u8; SUMMARY_LEN] = [
    0, 0, 2, 1, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 1,
];

/// The identifier of a slot: a length byte, then an [`id_value`]
/// (`02 01 07`, `04 03 D00001`); `None` for 0 or a malformed slot.
///
/// [`id_value`]: crate::tables::id_value
fn read_slot(b: &[u8]) -> Option<u32> {
    let n = usize::from(*b.first()?);
    crate::tables::parse_id_value(b.get(1..1 + n)?).filter(|&id| id != 0)
}

/// A field slot of 8 bytes: the length-prefixed identifier, zeros, and a
/// last byte `01` (`02 01 07 00 00 00 00 01`). `None` for 0 or an
/// identifier too large.
fn field_slot(id: u32) -> Option<[u8; 8]> {
    let v = crate::tables::id_value(id).filter(|_| id != 0)?;
    let mut s = [0; 8];
    s[0] = v.len() as u8;
    s.get_mut(1..1 + v.len())?.copy_from_slice(&v);
    s[7] = 1;
    Some(s)
}

/// A summary field's options, key `09` (FND-06 §2.2).
///
/// [`SummaryOptions::bytes`] starts from [`SummaryOptions::raw`] and
/// rewrites only the slots whose value changed, so the bytes the fields do
/// not cover round-trip: bytes 2–7 (🔸 an unused occurrence slot), unknown
/// option bits (🔸 `08`) and the leftover bytes after each identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummaryOptions {
    pub operation: SummaryOp,
    /// Byte 1 bit `04`: « Progressif » (Total, Count).
    pub running: bool,
    /// Bit `10`: restart for each sorted group of [`SummaryOptions::second`].
    pub restart: bool,
    /// Bit `01`: weighted average, standard deviation by population,
    /// subtotaled fraction.
    pub variant: bool,
    /// Bit `02`: repetitions summarised individually.
    pub individual: bool,
    /// Bytes 8–15: the summarised field.
    pub field: u32,
    /// Bytes 16–21: the second field's occurrence (`04 03 D00001`), `None`
    /// for `02 01 00 00`.
    pub occurrence: Option<u32>,
    /// Bytes 22–29: the weight or break field. It can stay stored while
    /// the options no longer use it.
    pub second: Option<u32>,
    /// The bytes as read; for a new summary, empty slots and zero
    /// leftovers.
    pub raw: [u8; SUMMARY_LEN],
}

impl SummaryOptions {
    /// A plain summary of field `field`, no second field.
    pub fn new(operation: SummaryOp, field: u32) -> Self {
        SummaryOptions {
            field,
            ..Self::decode(SUMMARY_TEMPLATE, operation)
        }
    }

    fn decode(raw: [u8; SUMMARY_LEN], operation: SummaryOp) -> Self {
        let bit = |b: u8| raw[1] & b != 0;
        SummaryOptions {
            operation,
            running: bit(RUNNING),
            restart: bit(RESTART),
            variant: bit(VARIANT),
            individual: bit(INDIVIDUAL),
            field: read_slot(&raw[8..16]).unwrap_or(0),
            occurrence: read_slot(&raw[16..22]),
            second: read_slot(&raw[22..30]),
            raw,
        }
    }

    /// Key `09`; `None` when not 30 bytes or of an unknown operation.
    pub fn parse(v: &[u8]) -> Option<Self> {
        let raw: [u8; SUMMARY_LEN] = v.try_into().ok()?;
        Some(Self::decode(raw, SummaryOp::from_byte(raw[0])?))
    }

    /// The 30 bytes of key `09`. An identifier too large for its slot is
    /// written as none.
    pub fn bytes(&self) -> [u8; SUMMARY_LEN] {
        let mut b = self.raw;
        b[0] = self.operation as u8;
        let mut opts = b[1] & !(RUNNING | RESTART | VARIANT | INDIVIDUAL);
        for (m, on) in [
            (RUNNING, self.running),
            (RESTART, self.restart),
            (VARIANT, self.variant),
            (INDIVIDUAL, self.individual),
        ] {
            if on {
                opts |= m;
            }
        }
        b[1] = opts;
        let none_field = |at: usize, b: &mut [u8; SUMMARY_LEN]| {
            b[at..at + 4].copy_from_slice(&NONE_SLOT);
            b[at + 6..at + 8].copy_from_slice(&[0, 1]);
        };
        if read_slot(&b[8..16]) != Some(self.field) {
            match field_slot(self.field) {
                Some(s) => b[8..16].copy_from_slice(&s),
                None => none_field(8, &mut b),
            }
        }
        if read_slot(&b[16..22]) != self.occurrence {
            match self.occurrence.and_then(crate::tables::id_value) {
                Some(v) if v.len() < 5 => {
                    b[16] = v.len() as u8;
                    b[17..17 + v.len()].copy_from_slice(&v);
                }
                _ => b[16..20].copy_from_slice(&NONE_SLOT),
            }
        }
        if read_slot(&b[22..30]) != self.second {
            match self.second.and_then(field_slot) {
                Some(s) => b[22..30].copy_from_slice(&s),
                None => none_field(22, &mut b),
            }
        }
        b
    }

    /// The definition for `fmfind`'s computation, field ids named from the
    /// table's catalog `fc`; `None` when the summarised field is not in it.
    /// The occurrence is dropped (fields of the same table, FND-06 §1).
    pub fn to_find(&self, fc: &crate::fields::FieldCatalog) -> Option<fmfind::summary::Summary> {
        use fmfind::summary::Operation as O;
        let name = |id: u32| fc.fields.get(&id).map(|f| f.name.clone());
        Some(fmfind::summary::Summary {
            operation: match self.operation {
                SummaryOp::Total => O::Total,
                SummaryOp::Average => O::Average,
                SummaryOp::Count => O::Count,
                SummaryOp::Minimum => O::Minimum,
                SummaryOp::Maximum => O::Maximum,
                SummaryOp::StdDev => O::StdDev,
                SummaryOp::Fraction => O::Fraction,
                SummaryOp::List => O::List,
            },
            field: name(self.field)?,
            running: self.running,
            restart: self.restart,
            variant: self.variant,
            individual: self.individual,
            second: self.second.and_then(name),
        })
    }
}
