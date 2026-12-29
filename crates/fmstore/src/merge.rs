//! LAY-09 v1.0: merge fields, merge variables and symbols in a text
//! object's text (`05/<object>/01`, XOR-5A).
//!
//! What is stored is not what layout mode shows:
//! - `<<C::n>>` is `<<` U+0001 U+0002 U+000E `0003D000020107>>` (v1.2
//!   §2.4): a prefix, then 5 bytes for the occurrence (`00` + its
//!   [`id_value`], `03 D00002`), then 2 for the field (`01 07`), in
//!   upper-case hex ([`encode_ref`], [`decode_ref`]). The prefix's second
//!   character is U+0001 for a field written without its occurrence
//!   (`<<t>>`), U+0002 with it; the third is the number of hex digits
//!   ([`merge_prefix`], v1.3: U+0010 when a field id above 127 takes two
//!   bytes, `02 80 7F` for field 255). Both prefixes and the bare hex are
//!   read; the prefix is always written;
//! - symbols are numbers: `{{1015}}` page, `{{1020}}` record, `{{1002}}`
//!   date, `{{1029}}` time ([`SYMBOLS`], named in the interface's language);
//! - everything else (`<<$$v>>`, an unknown `<<v>>`, `{{PageNumber}}`) is
//!   kept as typed.
//!
//! [`scan`] finds the `<<…>>` / `{{…}}` placeholders; [`to_stored`] and
//! [`to_display`] convert between the two forms over the file's names.
//! Choices (🔸): names match without case; an unqualified `<<field>>`
//! is a field of the layout's occurrence (`own`).
//! v1.11 §2.1.3: every symbol is `{{1000 + the Get code}}` (CAL-42b), so
//! `{{NomUtilisateur}}` is `{{1031}}` (`UserName`, `1F`): deduced by the
//! spec, not observed.

use crate::fields::read_fields;
use crate::occurrences::read_occurrences;
use crate::scripts::FieldRef;
use crate::tables::{id_value, parse_id_value};

/// LAY-09 v1.11 §2.1.3: every symbol: its number (1000 + the `Get` code of
/// CAL-42b §4.2), then the `Get` parameter's name in French and in English
/// (`fmformula::codes` and the app's `fr_names::GET`, checked against the
/// first by a test of `fmp12`). 🔸 Three without a known French name keep
/// the English one.
#[rustfmt::skip]
pub const SYMBOLS: &[(u32, &str, &str)] = &[
    (1001, "VersionApplication", "ApplicationVersion"),
    (1002, "DateActuelle", "CurrentDate"),
    (1003, "DernièreErreur", "LastError"),
    (1004, "NomRubriqueActive", "ActiveFieldName"),
    (1005, "NomFichier", "FileName"),
    (1006, "TailleFichier", "FileSize"),
    (1007, "NombreEnregTrouvés", "FoundCount"),
    (1008, "NomHôte", "HostName"),
    (1009, "NombreModèles", "LayoutCount"),
    (1010, "NomModèle", "LayoutName"),
    (1011, "NuméroModèle", "LayoutNumber"),
    (1012, "LangueSystème", "SystemLanguage"),
    (1013, "ModeFenêtre", "WindowMode"),
    (1014, "EtatMultiUtilisateur", "MultiUserState"),
    (1015, "NuméroPage", "PageNumber"),
    (1016, "PlateformeSystème", "SystemPlatform"),
    (1017, "NuméroRangéeTableExterneActive", "ActivePortalRowNumber"),
    (1018, "NomImprimante", "PrinterName"),
    (1019, "NombreEnregTotal", "TotalRecordCount"),
    (1020, "NuméroEnreg", "RecordNumber"),
    (1021, "NuméroRépétitionActive", "ActiveRepetitionNumber"),
    (1022, "NombreRequêtes", "RequestCount"),
    (1023, "ProfondeurEcran", "ScreenDepth"),
    (1024, "HauteurEcran", "ScreenHeight"),
    (1025, "LargeurEcran", "ScreenWidth"),
    (1026, "NomScript", "ScriptName"),
    (1027, "EtatTri", "SortState"),
    (1028, "VersionSystème", "SystemVersion"),
    (1029, "HeureActuelle", "CurrentTime"),
    (1030, "NombreUtilisateurs", "UserCount"),
    (1031, "NomUtilisateur", "UserName"),
    (1032, "NomCompte", "AccountName"),
    (1033, "DernierChoixMessage", "LastMessageChoice"),
    (1034, "NomPrivilègesActuels", "CurrentPrivilegeSetName"),
    (1035, "TouchesSpécialesActives", "ActiveModifierKeys"),
    (1036, "ProtocoleRéseau", "NetworkProtocol"),
    (1037, "IDEnreg", "RecordID"),
    (1038, "NombreModificationsEnreg", "RecordModificationCount"),
    (1039, "ContenuRubriqueActive", "ActiveFieldContents"),
    (1040, "CheminFichier", "FilePath"),
    (1041, "DétailDernièreErreur", "LastErrorDetail"),
    (1042, "AccèsModèle", "LayoutAccess"),
    (1043, "AccèsEnreg", "RecordAccess"),
    (1044, "EtatContrasteElevé", "HighContrastState"),
    (1045, "ApparenceSystème", "SystemAppearance"),
    (1046, "EtatZoneOutils", "StatusAreaState"),
    (1047, "EtatVueModèle", "LayoutViewState"),
    (1048, "NomFenêtre", "WindowName"),
    (1049, "HauteurFenêtre", "WindowHeight"),
    (1050, "FenêtreGauche", "WindowLeft"),
    (1051, "HautFenêtre", "WindowTop"),
    (1052, "FenêtreVisible", "WindowVisible"),
    (1053, "LargeurFenêtre", "WindowWidth"),
    (1054, "AdresseNICSystème", "SystemNICAddress"),
    (1055, "AdresseIPSystème", "SystemIPAddress"),
    (1056, "NomTableRubriqueActive", "ActiveFieldTableName"),
    (1057, "TailleSélectionActive", "ActiveSelectionSize"),
    (1058, "DébutSélectionActive", "ActiveSelectionStart"),
    (1059, "LangueApplication", "ApplicationLanguage"),
    (1060, "HorodatageHôteActuel", "CurrentHostTimestamp"),
    (1061, "NomTableModèle", "LayoutTableName"),
    (1062, "ParamètreScript", "ScriptParameter"),
    (1063, "HorodatageActuel", "CurrentTimestamp"),
    (1064, "HauteurFenêtreBureau", "WindowDesktopHeight"),
    (1065, "LargeurFenêtreBureau", "WindowDesktopWidth"),
    (1066, "HauteurContenuFenêtre", "WindowContentHeight"),
    (1067, "LargeurContenuFenêtre", "WindowContentWidth"),
    (1068, "NombreRépétitionsCalcul", "CalculationRepetitionNumber"),
    (1069, "PrivilègesEtendusActuels", "CurrentExtendedPrivileges"),
    (1070, "EtatAutoriserAnnulation", "AllowAbortState"),
    (1071, "EtatGestionErreurs", "ErrorCaptureState"),
    (1072, "CheminBureau", "DesktopPath"),
    (1073, "CheminDocuments", "DocumentsPath"),
    (1074, "CheminFileMaker", "FileMakerPath"),
    (1075, "AdresseIPHôte", "HostIPAddress"),
    (1076, "EtatIgnorerRequête", "RequestOmitState"),
    (1077, "CheminPréférences", "PreferencesPath"),
    (1078, "NombreEnregOuverts", "RecordOpenCount"),
    (1079, "EtatOuvertureEnregistrement", "RecordOpenState"),
    (1080, "RésultatScript", "ScriptResult"),
    (1081, "DisqueSystème", "SystemDrive"),
    (1082, "RégletteTexteVisible", "TextRulerVisible"),
    (1083, "EtatAutoriserBarreTexte", "AllowFormattingBarState"),
    (1084, "EtatUtiliserFormatsSystème", "UseSystemFormatsState"),
    (1085, "NiveauZoomFenêtre", "WindowZoomLevel"),
    (1086, "NomJeuMenuPersonnalisé", "CustomMenuSetName"),
    (1088, "NomObjetModèleActif", "ActiveLayoutObjectName"),
    (1089, "CheminTemporaire", "TemporaryPath"),
    (1090, "VersionApplicationHôte", "HostApplicationVersion"),
    (1091, "TouchesSpécialesDéclencheur", "TriggerModifierKeys"),
    (1092, "FrappeClavierDéclencheur", "TriggerKeystroke"),
    (1093, "ListingDocuments", "DocumentsPathListing"),
    (1094, "NomPrivilègesCompte", "AccountPrivilegeSetName"),
    (1095, "PrivilègesEtendusCompte", "AccountExtendedPrivileges"),
    (1096, "TexteRechercheRapide", "QuickFindText"),
    (1097, "PanneauActuelDéclencheur", "TriggerCurrentPanel"),
    (1098, "PanneauCibleDéclencheur", "TriggerTargetPanel"),
    (1099, "StyleFenêtre", "WindowStyle"),
    (1100, "PluginsFMInstallés", "InstalledFMPlugins"),
    (1101, "UUID", "UUID"),
    (1102, "IDPersistant", "PersistentID"),
    (1103, "EtatConnexion", "ConnectionState"),
    (1104, "CurrentTimeUTCMilliseconds", "CurrentTimeUTCMilliseconds"),
    (1105, "Appareil", "Device"),
    (1106, "OrientationFenêtre", "WindowOrientation"),
    (1107, "InfoGesteDéclencheur", "TriggerGestureInfo"),
    (1108, "EtatCryptage", "EncryptionState"),
    (1109, "EtatAnimationScript", "ScriptAnimationState"),
    (1110, "RubriquesModifiées", "ModifiedFields"),
    (1111, "TypeRéseau", "NetworkType"),
    (1112, "AttributsConnexion", "ConnectionAttributes"),
    (1113, "FacteurEchelleEcran", "ScreenScaleFactor"),
    (1115, "ArchitectureApplication", "ApplicationArchitecture"),
    (1116, "ÉvénementExterneDéclencheur", "TriggerExternalEvent"),
    (1117, "EtatClavierTactile", "TouchKeyboardState"),
    (1118, "EtatBarreMenus", "MenubarState"),
    (1119, "EvénementsSurveillanceZone", "RegionMonitorEvents"),
    (1120, "NomGroupeCompte", "AccountGroupName"),
    (1121, "NuméroEnregActif", "ActiveRecordNumber"),
    (1122, "UUIDnombre", "UUIDNumber"),
    (1123, "InfoFichierDonnéesOuvert", "OpenDataFileInfo"),
    (1124, "TypeCompte", "AccountType"),
    (1125, "NombrePages", "PageCount"),
    (1126, "ÉlementsLocaleSystème", "SystemLocaleElements"),
    (1127, "ÉlementsLocaleFichier", "FileLocaleElements"),
    (1128, "PluginsFMInstallésEnJSON", "InstalledFMPluginsAsJSON"),
    (1129, "IdentifiantDeSession", "SessionIdentifier"),
    (1130, "NomFichierCache", "CacheFileName"),
    (1131, "CheminFichierCache", "CacheFilePath"),
    (1132, "EtatOuvertureTransaction", "TransactionOpenState"),
    (1133, "CurrentTimeUTCMicroseconds", "CurrentTimeUTCMicroseconds"),
    (1134, "EmplacementDernièreErreur", "LastErrorLocation"),
    (1135, "JetonsUtilisésDernièreAction", "LastStepTokensUsed"),
    (1136, "RevertTransactionOnErrorState", "RevertTransactionOnErrorState"),
    (1137, "StockageSystèmeDisponible", "SystemStorageAvailable"),
    (1139, "JoursRestantsMotDePasse", "AccountPasswordDaysRemaining"),
    (1140, "UUIDFenetre", "WindowUUID"),
    (1141, "ÉtatAccèsGuidé", "GuidedAccessState"),
];
pub const SYM_DATE: u32 = 1002;
pub const SYM_PAGE: u32 = 1015;
pub const SYM_RECORD: u32 = 1020;
pub const SYM_TIME: u32 = 1029;
/// v1.11 §2.1.3: *Symbole du nom*, `UserName` (`1F`) + 1000. Deduced by
/// the spec from the other symbols, not observed.
pub const SYM_USER: u32 = 1031;

/// `text` with each `<<inner>>` (`open` = `'<'`) or `{{inner}}` (`'{'`)
/// replaced by `f(open, inner)`; `None` keeps it as it is.
pub fn scan(text: &str, mut f: impl FnMut(char, &str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(['<', '{']) {
        let open = if rest[i..].starts_with("<<") {
            Some(('<', ">>"))
        } else if rest[i..].starts_with("{{") {
            Some(('{', "}}"))
        } else {
            None
        };
        let hit = open.and_then(|(c, close)| {
            let inner = &rest[i + 2..];
            let end = inner.find(close)?;
            Some((f(c, &inner[..end])?, i + 2 + end + 2))
        });
        out.push_str(&rest[..i]);
        match hit {
            Some((v, next)) => {
                out.push_str(&v);
                rest = &rest[next..];
            }
            None => {
                out.push_str(&rest[i..i + 1]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// LAY-09 v1.5 §2.5: whether `text` holds a placeholder (`<<…>>` or
/// `{{…}}`, not empty), which sets bit `08` of the text object's 7.1 when
/// written. Merge fields by name count too (🔸 FileMaker writes them by
/// reference; BaseCraft's own name forms stay live).
pub fn has_placeholder(text: &str) -> bool {
    let mut hit = false;
    scan(text, |_, inner| {
        hit |= !inner.is_empty();
        None
    });
    hit
}

/// LAY-09 v1.6 §2.5, « Writing a file »: whether `text` holds a
/// placeholder in stored form: a symbol's number, a merge field by
/// reference, a merge variable (`<<$$v>>`, `<<$$>>`) or a layout
/// calculation (`<<ƒ:…>>`). A name FileMaker resolves to nothing is text.
pub fn has_stored_placeholder(text: &str) -> bool {
    let mut hit = false;
    scan(text, |open, inner| {
        hit |= match open {
            '<' => inner.starts_with(['$', 'ƒ']) || decode_ref(inner).is_some(),
            _ => !inner.is_empty() && inner.bytes().all(|c| c.is_ascii_digit()),
        };
        None
    });
    hit
}

/// §2.5: whether a text object's placeholders are replaced when drawn:
/// bit `08` of its 7.1 (`flags`); not stored (an object not read from a
/// file), whether its text holds one ([`has_placeholder`]).
pub fn live(flags: Option<u64>, text: &str) -> bool {
    flags.map_or_else(|| has_placeholder(text), |f| f & 8 != 0)
}

/// §2.5 (P06): text pasted as layout XML with `<TextObj flags="8">`,
/// converted as typed text is: symbol names to numbers, merge fields by
/// name to references ([`to_stored`]); `own` is the layout's occurrence.
pub fn pasted(file: &[u8], own: Option<u32>, flags: u64, text: &str) -> String {
    if flags & 8 != 0 {
        to_stored(file, own, text)
    } else {
        text.to_string()
    }
}

/// The stored hex of a merge field (`0003D000020107`).
pub fn encode_ref(r: FieldRef) -> Option<String> {
    let pad = |v: Vec<u8>, n: usize| [vec![0; n.saturating_sub(v.len())], v].concat();
    let b = [pad(id_value(r.occurrence)?, 5), pad(id_value(r.field)?, 2)].concat();
    Some(b.iter().map(|b| format!("{b:02X}")).collect())
}

/// LAY-09 v1.3 §2.4: the prefix before `digits` hex digits: U+0001,
/// then U+0001 for a field written without its occurrence name (`<<t>>`)
/// or U+0002 with it (`<<fnd::t>>`), then the number of hex digits
/// (U+000E for 14, U+0010 for 16).
pub fn merge_prefix(qualified: bool, digits: usize) -> String {
    let len = char::from_u32(digits as u32).unwrap_or('\u{e}');
    format!("\u{1}{}{len}", if qualified { '\u{2}' } else { '\u{1}' })
}

/// The stored inside of `<<…>>` for field `r`: the prefix (`qualified`:
/// written with its occurrence name) and the hex.
pub fn encode_merge(r: FieldRef, qualified: bool) -> Option<String> {
    let hex = encode_ref(r)?;
    Some(format!("{}{hex}", merge_prefix(qualified, hex.len())))
}

/// The hex of a stored merge field and whether it was written without
/// its occurrence name: after a [`merge_prefix`] whose length character
/// matches, or bare (`false`).
fn strip_prefix(s: &str) -> (&str, bool) {
    let mut c = s.chars();
    match (c.next(), c.next(), c.next()) {
        (Some('\u{1}'), Some(q @ ('\u{1}' | '\u{2}')), Some(n))
            if n as usize == c.as_str().len() =>
        {
            (c.as_str(), q == '\u{1}')
        }
        _ => (s, false),
    }
}

/// The field of a stored merge field's hex, after [`merge_prefix`] or
/// bare; `None` when it is not one.
pub fn decode_ref(s: &str) -> Option<FieldRef> {
    let s = strip_prefix(s).0;
    if s.len() < 14 || !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<_>>()?;
    let id = |b: &[u8]| parse_id_value(&b[b.iter().position(|&x| x != 0)?..]);
    Some(FieldRef {
        occurrence: id(&b[..5])?,
        field: id(&b[5..])?,
    })
}

/// A symbol's number from its name in the interface's language (§2.3: a
/// French FileMaker keeps `{{PageNumber}}` as typed). 🔸 An English
/// interface takes the French names too.
pub fn symbol_number(name: &str) -> Option<u32> {
    let en = crate::english::is_english();
    SYMBOLS
        .iter()
        .find(|s| s.1 == name || en && s.2 == name)
        .map(|s| s.0)
}

/// A symbol's name in the interface's language from its number.
pub fn symbol_name(n: u32) -> Option<&'static str> {
    let s = SYMBOLS.iter().find(|s| s.0 == n)?;
    Some(if crate::english::is_english() {
        s.2
    } else {
        s.1
    })
}

/// Display form → stored form; `field` resolves `<<occurrence::field>>`
/// (`Some(occurrence)`) and `<<field>>` (`None`).
pub fn to_stored_with(
    display: &str,
    field: impl Fn(Option<&str>, &str) -> Option<FieldRef>,
) -> String {
    scan(display, |open, inner| match open {
        '<' => {
            let (o, f) = match inner.split_once("::") {
                Some((o, f)) => (Some(o), f),
                None => (None, inner),
            };
            Some(format!("<<{}>>", encode_merge(field(o, f)?, o.is_some())?))
        }
        _ => Some(format!("{{{{{}}}}}", symbol_number(inner)?)),
    })
}

/// Stored form → display form; `name` gives `(occurrence, field)`. A
/// field stored after U+0001 U+0001 shows without its occurrence.
pub fn to_display_with(
    stored: &str,
    name: impl Fn(FieldRef) -> Option<(String, String)>,
) -> String {
    scan(stored, |open, inner| match open {
        '<' => {
            let (o, f) = name(decode_ref(inner)?)?;
            Some(if strip_prefix(inner).1 {
                format!("<<{f}>>")
            } else {
                format!("<<{o}::{f}>>")
            })
        }
        _ => Some(format!("{{{{{}}}}}", symbol_name(inner.parse().ok()?)?)),
    })
}

/// An occurrence: (id, name, its fields as (id, name)).
type Named = (u32, String, Vec<(u32, String)>);

/// The occurrences of `file` with their fields.
fn names(file: &[u8]) -> Vec<Named> {
    read_occurrences(file)
        .unwrap_or_default()
        .into_values()
        .map(|o| {
            let fields = o
                .def
                .filter(|d| d.source == 0)
                .and_then(|d| read_fields(file, d.table).ok())
                .map(|c| c.list().iter().map(|f| (f.id, f.name.clone())).collect())
                .unwrap_or_default();
            (o.id, o.name, fields)
        })
        .collect()
}

/// [`to_stored_with`] over `file`'s occurrences and fields; `own` is
/// the layout's occurrence, for `<<field>>`.
pub fn to_stored(file: &[u8], own: Option<u32>, display: &str) -> String {
    let all = names(file);
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    to_stored_with(display, |o, f| {
        let (occ, _, fields) = all.iter().find(|x| match o {
            Some(o) => same(&x.1, o),
            None => Some(x.0) == own,
        })?;
        let (field, _) = fields.iter().find(|x| same(&x.1, f))?;
        Some(FieldRef {
            occurrence: *occ,
            field: *field,
        })
    })
}

/// [`to_display_with`] over `file`'s occurrences and fields.
pub fn to_display(file: &[u8], stored: &str) -> String {
    let all = names(file);
    to_display_with(stored, |r| {
        let (_, o, fields) = all.iter().find(|x| x.0 == r.occurrence)?;
        let (_, f) = fields.iter().find(|x| x.0 == r.field)?;
        Some((o.clone(), f.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_and_scan() {
        let c = FieldRef {
            occurrence: 1_065_090,
            field: 7,
        };
        assert_eq!(encode_ref(c).as_deref(), Some("0003D000020107"));
        assert_eq!(decode_ref("0003D000020107"), Some(c));
        // v1.1 §2.4, MF01: the prefixed form of the starter solutions.
        let tasks = FieldRef {
            occurrence: parse_id_value(&[3, 0xD0, 0, 4]).unwrap_or(0),
            field: 9,
        };
        assert_eq!(decode_ref("\u{1}\u{1}\u{e}0003D000040109"), Some(tasks));
        // v1.2 §2.4, MF03: U+0002 for a field written with its occurrence;
        // the writer writes the prefix.
        assert_eq!(decode_ref("\u{1}\u{2}\u{e}0003D000040109"), Some(tasks));
        assert_eq!(
            to_stored_with("QD <<n>> <<C::t>>", |_, _| Some(c)),
            "QD <<\u{1}\u{1}\u{e}0003D000020107>> <<\u{1}\u{2}\u{e}0003D000020107>>"
        );
        let shown = to_display_with(
            "<<\u{1}\u{1}\u{e}0003D000020107>> <<\u{1}\u{2}\u{e}0003D000020107>>",
            |_| Some(("C".into(), "n".into())),
        );
        assert_eq!(shown, "<<n>> <<C::n>>");
        assert_eq!(decode_ref("v"), None);
        // v1.3 §2.4, MF06: a two-byte field id takes U+0010 and 16 digits.
        let at = |field| FieldRef {
            occurrence: parse_id_value(&[3, 0xD0, 0, 1]).unwrap_or(0),
            field,
        };
        for (f, hex) in [
            (255, "0003D0000102807F"),
            (256, "0003D00001028080"),
            (259, "0003D00001028083"),
        ] {
            let want = format!("\u{1}\u{2}\u{10}{hex}");
            assert_eq!(encode_merge(at(f), true).as_deref(), Some(want.as_str()));
            assert_eq!(decode_ref(&want), Some(at(f)));
        }
        let id = encode_merge(at(11), true);
        assert_eq!(id.as_deref(), Some("\u{1}\u{2}\u{e}0003D00001010B"));
        // A length character that does not match is not a prefix.
        assert_eq!(decode_ref("\u{1}\u{2}\u{e}0003D0000102807F"), None);
        let s = scan("a<<<x>> {{y}} <<z", |o, i| Some(format!("[{o}{i}]")));
        assert_eq!(s, "a[<<x] [{y] <<z");
        // v1.5 §2.5: the bit, or (not stored) a placeholder in the text.
        assert!(has_placeholder("PA {{1015}}") && has_placeholder("V=<<$$v>>"));
        assert!(!has_placeholder("a < b {x} <<>>"));
        // §2.5, the bit written: stored forms only.
        for t in [
            "{{1015}}",
            "<<$$v>>",
            "<<ƒ:1>>",
            &format!("<<{}>>", "0003D000020107"),
        ] {
            assert!(has_stored_placeholder(t), "{t}");
        }
        assert!(!has_stored_placeholder("N=<<v>> {{PageNumber}} {{}}"));
        // As typed in Layout mode, before the names are resolved.
        for t in ["<<Name>>", "{{NuméroPage}}"] {
            assert_eq!(crate::layouts::text_flags_for(t), 8, "{t}");
        }
        // v1.11 §2.1.3: every symbol, in the interface's language.
        let typed = |t: &str| to_stored_with(t, |_, _| None);
        let shown = |t: &str| to_display_with(t, |_| None);
        assert_eq!(
            typed("{{AccèsEnreg}} {{PageNumber}}"),
            "{{1043}} {{PageNumber}}"
        );
        assert_eq!(shown("{{1075}}"), "{{AdresseIPHôte}}");
        crate::english::set_english(true);
        assert_eq!(
            typed("{{RecordAccess}} {{PageNumber}}"),
            "{{1043}} {{1015}}"
        );
        assert_eq!(shown("{{1043}}"), "{{RecordAccess}}");
        crate::english::set_english(false);
        assert!(live(Some(8), "x") && live(Some(10), "x"));
        assert!(!live(Some(0), "PA {{1015}}") && !live(Some(2), "<<t>>"));
        assert!(live(None, "PA {{1015}}") && !live(None, "PA"));
    }
}
