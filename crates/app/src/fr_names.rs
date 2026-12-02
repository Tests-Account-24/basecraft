//! French function names (CAL-01 v1.2 §2.7): English name, French name,
//! whether FileMaker shows it without parentheses. 🔸 Only the pairs marked
//! « evaluated » were checked by evaluation; the others are paired by meaning.

/// (English, French, no parentheses, evaluated).
pub const FUNCTIONS: &[(&str, &str, bool, bool)] = &[
    ("Char", "Caractere", false, false),
    ("Code", "Code", false, false),
    ("Exact", "EstEgal", false, false),
    ("Filter", "Filtre", false, false),
    ("FilterValues", "ValeursFiltre", false, false),
    ("GetAsCSS", "ObtenirCSS", false, false),
    ("GetAsNumber", "ObtenirNombre", false, false),
    ("GetAsSVG", "ObtenirSVG", false, false),
    ("GetAsText", "ObtenirTexte", false, true),
    ("GetAsURLEncoded", "ObtenirURLCodee", false, false),
    ("GetValue", "ObtenirValeur", false, false),
    ("Left", "Debut", false, false),
    ("LeftValues", "ValeursDebut", false, false),
    ("LeftWords", "MotsDebut", false, false),
    ("Length", "Longueur", false, true),
    ("Lower", "Minuscule", false, false),
    ("Middle", "Extrait", false, false),
    ("MiddleValues", "ValeursExtraites", false, false),
    ("MiddleWords", "MotsExtraits", false, false),
    ("PatternCount", "Occurrences", false, false),
    ("Position", "Position", false, false),
    ("Proper", "NomPropre", false, false),
    ("Quote", "Citation", false, false),
    ("Replace", "Remplace", false, false),
    ("Right", "Fin", false, false),
    ("RightValues", "ValeursFin", false, false),
    ("RightWords", "MotsFin", false, false),
    ("SerialIncrement", "IncrementSerie", false, false),
    ("SortValues", "SortValues", false, false),
    ("Substitute", "Substituer", false, false),
    ("Trim", "SupprimerEspace", false, false),
    ("TrimAll", "SupprimerTypeEspace", false, false),
    ("UniqueValues", "UniqueValues", false, false),
    ("Upper", "Majuscule", false, true),
    ("ValueCount", "DecompteValeurs", false, false),
    ("WordCount", "NombreMots", false, false),
    ("RGB", "RVB", false, false),
    ("TextColor", "CouleurTexte", false, false),
    ("TextColorRemove", "SupprimerCouleurTexte", false, false),
    ("TextFont", "PoliceTexte", false, false),
    ("TextFontRemove", "SupprimerPoliceTexte", false, false),
    ("TextFormatRemove", "SupprimerFormatTexte", false, false),
    ("TextSize", "TailleTexte", false, false),
    ("TextSizeRemove", "SupprimerTailleTexte", false, false),
    ("TextStyleAdd", "AjoutStyleTexte", false, false),
    ("TextStyleRemove", "SupprimerStyleTexte", false, false),
    ("Abs", "Abs", false, false),
    ("Ceiling", "Plafond", false, false),
    ("Combination", "Combinaison", false, false),
    ("Div", "Div", false, false),
    ("Exp", "Exp", false, false),
    ("Factorial", "Factoriel", false, false),
    ("Floor", "Plancher", false, false),
    ("Int", "Ent", false, false),
    ("Lg", "Lg", false, false),
    ("Ln", "Ln", false, false),
    ("Log", "Log", false, false),
    ("Mod", "Mod", false, false),
    ("Random", "Alea", true, false),
    ("Round", "Arrondi", false, true),
    ("SetPrecision", "Precision", false, false),
    ("Sign", "Signe", false, false),
    ("Sqrt", "Racine", false, false),
    ("Truncate", "Tronque", false, false),
    ("Acos", "Acos", false, false),
    ("Asin", "Asin", false, false),
    ("Atan", "Atan", false, false),
    ("Cos", "Cos", false, false),
    ("Degrees", "Degres", false, false),
    ("Pi", "Pi", true, false),
    ("Radians", "Radians", false, false),
    ("Sin", "Sin", false, false),
    ("Tan", "Tan", false, false),
    ("FV", "Vc", false, false),
    ("NPV", "Npv", false, false),
    ("PMT", "Remboursement", false, false),
    ("PV", "Va", false, false),
    ("Date", "Date", false, false),
    ("Day", "Jour", false, false),
    ("DayName", "NomJour", false, false),
    ("DayOfWeek", "JourSemaine", false, false),
    ("DayOfYear", "JourAnnee", false, false),
    ("GetAsDate", "ObtenirDate", false, false),
    ("GetAsTime", "ObtenirHeure", false, false),
    ("GetAsTimestamp", "ObtenirHorodatage", false, false),
    ("Hour", "Heures", false, false),
    ("Minute", "Minutes", false, false),
    ("Month", "Mois", false, false),
    ("MonthName", "NomMois", false, false),
    ("Seconds", "Secondes", false, false),
    ("Time", "Heure", false, false),
    ("Timestamp", "Horodatage", false, false),
    ("WeekOfYear", "SemaineAnnee", false, false),
    ("WeekOfYearFiscal", "SemaineExercice", false, false),
    ("Year", "Annee", false, false),
    ("Average", "Moyenne", false, false),
    ("Count", "Decompte", false, false),
    ("Extend", "Multivaluee", false, false),
    ("GetRepetition", "ObtenirRepetition", false, false),
    ("Last", "Derniere", false, false),
    ("List", "Liste", false, false),
    ("Max", "Max", false, false),
    ("Min", "Min", false, false),
    ("StDev", "EcartType", false, false),
    ("StDevP", "EcartTypePop", false, false),
    ("Sum", "Somme", false, false),
    ("Variance", "Variance", false, false),
    ("VarianceP", "VarianceP", false, false),
    ("Case", "Cas", false, true),
    ("Choose", "Choisir", false, false),
    ("Evaluate", "Evaluation", false, false),
    ("EvaluationError", "ErreurEvaluation", false, false),
    ("GetAsBoolean", "ObtenirCommeBooleen", false, false),
    ("GetField", "ResultatRubrique", false, false),
    ("GetNthRecord", "ObtenirEniemeEnreg", false, false),
    ("GetSummary", "Recapitulatif", false, false),
    ("If", "Si", false, true),
    ("IsEmpty", "EstVide", false, false),
    ("IsValid", "EstCorrect", false, false),
    ("IsValidExpression", "EstExpressionValide", false, false),
    ("Let", "Definir", false, false),
    ("Lookup", "ReferenceExterne", false, false),
    ("LookupNext", "ReferenceExterneSuivante", false, false),
    ("Self", "Contenu", true, false),
    ("SetRecursion", "DefinirRecursion", false, false),
    ("While", "TantQue", false, false),
    ("JSONDeleteElement", "JSONDeleteElement", false, false),
    ("JSONFormatElements", "JSONFormatElements", false, false),
    ("JSONGetElement", "JSONGetElement", false, false),
    ("JSONGetElementType", "JSONGetElementType", false, false),
    ("JSONListKeys", "JSONListKeys", false, false),
    ("JSONListValues", "JSONListValues", false, false),
    ("JSONMakeArray", "JSONMakeArray", false, false),
    ("JSONParse", "JSONParse", false, false),
    ("JSONParsedState", "JSONParsedState", false, false),
    ("JSONSetElement", "JSONSetElement", false, false),
    ("Base64Decode", "Base64Decode", false, false),
    ("Base64Encode", "Base64Encode", false, false),
    ("Base64EncodeRFC", "Base64EncodeRFC", false, false),
    ("CryptAuthCode", "CryptAuthCode", false, false),
    ("CryptDecrypt", "CryptDecrypt", false, false),
    ("CryptDecryptBase64", "CryptDecryptBase64", false, false),
    ("CryptDigest", "CryptDigest", false, false),
    ("CryptEncrypt", "CryptEncrypt", false, false),
    ("CryptEncryptBase64", "CryptEncryptBase64", false, false),
    (
        "CryptGenerateSignature",
        "CryptGenerateSignature",
        false,
        false,
    ),
    ("CryptVerifySignature", "CryptVerifySignature", false, false),
    (
        "GetContainerAttribute",
        "ObtenirAttributConteneur",
        false,
        false,
    ),
    ("GetHeight", "ObtenirHauteur", false, false),
    ("GetLiveText", "ObtenirTexteEnDirect", false, false),
    (
        "GetLiveTextAsJSON",
        "ObtenirTexteEnDirectEnJSON",
        false,
        false,
    ),
    ("GetTextFromPDF", "ObtenirTexteDepuisPDF", false, false),
    ("GetThumbnail", "ObtenirMiniature", false, false),
    ("GetWidth", "ObtenirLargeur", false, false),
    ("HexDecode", "HexDecode", false, false),
    ("HexEncode", "HexEncode", false, false),
    ("ReadQRCode", "LireCodeQR", false, false),
    ("TextDecode", "TextDecode", false, false),
    ("TextEncode", "TextEncode", false, false),
    ("VerifyContainer", "VerifierConteneur", false, false),
    ("BaseTableComment", "CommentaireTableDeBase", false, false),
    ("BaseTableIDs", "IDsTablesBase", false, false),
    ("BaseTableNames", "NomsTablesBase", false, false),
    ("DatabaseNames", "NomsBases", true, false),
    ("FieldAnnotation", "AnnotationRubrique", false, false),
    ("FieldBounds", "TailleRubrique", false, false),
    ("FieldComment", "CommentaireRubrique", false, false),
    ("FieldDisplayNames", "NomsAffichageRubrique", false, false),
    ("FieldIDs", "IDsRubriques", false, false),
    ("FieldNames", "NomsRubriques", false, false),
    ("FieldRepetitions", "ValeursRubrique", false, false),
    ("FieldStyle", "StyleRubrique", false, false),
    ("FieldType", "TypeRubrique", false, false),
    (
        "GetNextSerialValue",
        "ResultatValeurSerieSuivante",
        false,
        false,
    ),
    ("LayoutIDs", "IDsModeles", false, false),
    ("LayoutNames", "NomsModeles", false, false),
    ("LayoutObjectNames", "NomsObjetsModeles", false, false),
    ("RelationInfo", "InfosLien", false, false),
    ("ScriptIDs", "IDsScripts", false, false),
    ("ScriptNames", "NomsScripts", false, false),
    ("TableIDs", "IDsTables", false, false),
    ("TableNames", "NomsTables", false, false),
    ("ValueListIDs", "IDsListesValeurs", false, false),
    ("ValueListItems", "ElementsListeValeurs", false, false),
    ("ValueListNames", "NomsListesValeurs", false, false),
    ("WindowNames", "NomsFenetres", false, false),
    (
        "ConvertFromFileMakerPath",
        "ConvertFromFileMakerPath",
        false,
        false,
    ),
    (
        "ConvertToFileMakerPath",
        "ConvertToFileMakerPath",
        false,
        false,
    ),
    ("GetAddonInfo", "ObtenirInfoExtension", false, false),
    ("GetBaseTableName", "ObtenirNomTableBase", false, false),
    ("GetFieldName", "ObtenirNomRubrique", false, false),
    (
        "GetLayoutObjectAttribute",
        "ObtenirAttributObjetModele",
        false,
        false,
    ),
    (
        "GetLayoutObjectOwnerInfo",
        "ObtenirInfoProprietaireObjetModele",
        false,
        false,
    ),
    (
        "GetPersistentData",
        "ObtenirDonnéesPersistantes",
        false,
        false,
    ),
    (
        "GetRecordIDsFromFoundSet",
        "ObtenirIDEnregistrementDansJeuTrouvé",
        false,
        false,
    ),
    ("LayoutObjectUUID", "UUIDObjetModele", true, false),
    (
        "ListPersistentDataIDs",
        "ListeIDDonnéesPersistantes",
        false,
        false,
    ),
    (
        "GetAVPlayerAttribute",
        "ObtenirAttributAVPlayer",
        false,
        false,
    ),
    ("GetSensor", "ObtenirCapteur", false, false),
    ("Location", "Emplacement", false, false),
    ("LocationValues", "ValeursEmplacement", false, false),
    ("RangeBeacons", "DetecterBeacons", false, false),
    ("DayNameJ", "NomJourJ", false, false),
    ("Furigana", "Furigana", false, false),
    ("Hiragana", "Hiragana", false, false),
    ("KanaHankaku", "KanaHankaku", false, false),
    ("KanaZenkaku", "KanaZenkaku", false, false),
    ("KanjiNumeral", "ChiffreKanji", false, false),
    ("Katakana", "Katakana", false, false),
    ("MonthNameJ", "NomMoisJ", false, false),
    ("NumToJText", "NombreVersTexteJ", false, false),
    ("RomanHankaku", "RomanHankaku", false, false),
    ("RomanZenkaku", "RomanZenkaku", false, false),
    ("YearName", "NomAnnee", false, false),
    ("AddEmbeddings", "AddEmbeddings", false, false),
    ("ComputeModel", "ComputeModel", false, false),
    ("CosineSimilarity", "CosineSimilarity", false, false),
    ("GetEmbedding", "GetEmbedding", false, false),
    ("GetEmbeddingAsFile", "GetEmbeddingAsFile", false, false),
    ("GetEmbeddingAsText", "GetEmbeddingAsText", false, false),
    ("GetFieldsOnLayout", "GetFieldsOnLayout", false, false),
    ("GetModelAttributes", "GetModelAttributes", false, false),
    ("GetRAGSpaceInfo", "GetRAGSpaceInfo", false, false),
    ("GetTableDDL", "GetTableDDL", false, false),
    ("GetTokenCount", "GetTokenCount", false, false),
    ("NormalizeEmbedding", "NormalizeEmbedding", false, false),
    ("PredictFromModel", "PredictFromModel", false, false),
    ("SubtractEmbeddings", "SubtractEmbeddings", false, false),
    ("ExecuteSQL", "ExecuterSQL", false, false),
    ("ExecuteSQLe", "ExecuterSQLe", false, false),
];

/// `Get` parameters: (English, French). 🔸 all paired by meaning.
pub const GET: &[(&str, &str)] = &[
    ("AccountExtendedPrivileges", "PrivilègesEtendusCompte"),
    ("AccountGroupName", "NomGroupeCompte"),
    ("AccountName", "NomCompte"),
    ("AccountPasswordDaysRemaining", "JoursRestantsMotDePasse"),
    ("AccountPrivilegeSetName", "NomPrivilègesCompte"),
    ("AccountType", "TypeCompte"),
    ("ApplicationLanguage", "LangueApplication"),
    ("CurrentExtendedPrivileges", "PrivilègesEtendusActuels"),
    ("CurrentPrivilegeSetName", "NomPrivilègesActuels"),
    ("FileLocaleElements", "ÉlementsLocaleFichier"),
    ("PersistentID", "IDPersistant"),
    ("SessionIdentifier", "IdentifiantDeSession"),
    ("SystemLanguage", "LangueSystème"),
    ("SystemLocaleElements", "ÉlementsLocaleSystème"),
    ("UserName", "NomUtilisateur"),
    ("UseSystemFormatsState", "EtatUtiliserFormatsSystème"),
    ("ApplicationArchitecture", "ArchitectureApplication"),
    ("ApplicationVersion", "VersionApplication"),
    ("CacheFileName", "NomFichierCache"),
    ("CacheFilePath", "CheminFichierCache"),
    ("DesktopPath", "CheminBureau"),
    ("DocumentsPath", "CheminDocuments"),
    ("DocumentsPathListing", "ListingDocuments"),
    ("EncryptionState", "EtatCryptage"),
    ("FileMakerPath", "CheminFileMaker"),
    ("FileName", "NomFichier"),
    ("FilePath", "CheminFichier"),
    ("FileSize", "TailleFichier"),
    ("InstalledFMPlugins", "PluginsFMInstallés"),
    ("InstalledFMPluginsAsJSON", "PluginsFMInstallésEnJSON"),
    ("OpenDataFileInfo", "InfoFichierDonnéesOuvert"),
    ("PreferencesPath", "CheminPréférences"),
    ("SystemAppearance", "ApparenceSystème"),
    ("SystemDrive", "DisqueSystème"),
    ("SystemPlatform", "PlateformeSystème"),
    ("SystemStorageAvailable", "StockageSystèmeDisponible"),
    ("SystemVersion", "VersionSystème"),
    ("TemporaryPath", "CheminTemporaire"),
    ("AllowFormattingBarState", "EtatAutoriserBarreTexte"),
    ("CustomMenuSetName", "NomJeuMenuPersonnalisé"),
    ("LayoutAccess", "AccèsModèle"),
    ("LayoutCount", "NombreModèles"),
    ("LayoutName", "NomModèle"),
    ("LayoutNumber", "NuméroModèle"),
    ("LayoutTableName", "NomTableModèle"),
    ("LayoutViewState", "EtatVueModèle"),
    ("MenubarState", "EtatBarreMenus"),
    ("PageCount", "NombrePages"),
    ("PageNumber", "NuméroPage"),
    ("PrinterName", "NomImprimante"),
    ("StatusAreaState", "EtatZoneOutils"),
    ("TextRulerVisible", "RégletteTexteVisible"),
    ("WindowContentHeight", "HauteurContenuFenêtre"),
    ("WindowContentWidth", "LargeurContenuFenêtre"),
    ("WindowDesktopHeight", "HauteurFenêtreBureau"),
    ("WindowDesktopWidth", "LargeurFenêtreBureau"),
    ("WindowHeight", "HauteurFenêtre"),
    ("WindowLeft", "FenêtreGauche"),
    ("WindowMode", "ModeFenêtre"),
    ("WindowName", "NomFenêtre"),
    ("WindowOrientation", "OrientationFenêtre"),
    ("WindowStyle", "StyleFenêtre"),
    ("WindowTop", "HautFenêtre"),
    ("WindowUUID", "UUIDFenetre"),
    ("WindowVisible", "FenêtreVisible"),
    ("WindowWidth", "LargeurFenêtre"),
    ("WindowZoomLevel", "NiveauZoomFenêtre"),
    ("FoundCount", "NombreEnregTrouvés"),
    ("ModifiedFields", "RubriquesModifiées"),
    ("QuickFindText", "TexteRechercheRapide"),
    ("RecordAccess", "AccèsEnreg"),
    ("RecordID", "IDEnreg"),
    ("RecordModificationCount", "NombreModificationsEnreg"),
    ("RecordNumber", "NuméroEnreg"),
    ("RecordOpenCount", "NombreEnregOuverts"),
    ("RecordOpenState", "EtatOuvertureEnregistrement"),
    ("RequestCount", "NombreRequêtes"),
    ("RequestOmitState", "EtatIgnorerRequête"),
    (
        "RevertTransactionOnErrorState",
        "EtatAnnulerTransactionSurErreur",
    ),
    ("SortState", "EtatTri"),
    ("TotalRecordCount", "NombreEnregTotal"),
    ("TransactionOpenState", "EtatOuvertureTransaction"),
    ("ActiveFieldContents", "ContenuRubriqueActive"),
    ("ActiveFieldName", "NomRubriqueActive"),
    ("ActiveFieldTableName", "NomTableRubriqueActive"),
    ("ActiveLayoutObjectName", "NomObjetModèleActif"),
    ("ActivePortalRowNumber", "NuméroRangéeTableExterneActive"),
    ("ActiveRecordNumber", "NuméroEnregActif"),
    ("ActiveRepetitionNumber", "NuméroRépétitionActive"),
    ("ActiveSelectionSize", "TailleSélectionActive"),
    ("ActiveSelectionStart", "DébutSélectionActive"),
    ("CalculationRepetitionNumber", "NombreRépétitionsCalcul"),
    ("CurrentDate", "DateActuelle"),
    ("CurrentHostTimestamp", "HorodatageHôteActuel"),
    ("CurrentTime", "HeureActuelle"),
    ("CurrentTimestamp", "HorodatageActuel"),
    (
        "CurrentTimeUTCMicroseconds",
        "HeureActuelleUTCMicrosecondes",
    ),
    (
        "CurrentTimeUTCMilliseconds",
        "HeureActuelleUTCMillisecondes",
    ),
    ("AllowAbortState", "EtatAutoriserAnnulation"),
    ("ErrorCaptureState", "EtatGestionErreurs"),
    ("LastError", "DernièreErreur"),
    ("LastErrorDetail", "DétailDernièreErreur"),
    ("LastErrorLocation", "EmplacementDernièreErreur"),
    ("LastMessageChoice", "DernierChoixMessage"),
    ("LastStepTokensUsed", "JetonsUtilisésDernièreAction"),
    ("ScriptAnimationState", "EtatAnimationScript"),
    ("ScriptName", "NomScript"),
    ("ScriptParameter", "ParamètreScript"),
    ("ScriptResult", "RésultatScript"),
    ("TriggerCurrentPanel", "PanneauActuelDéclencheur"),
    ("TriggerExternalEvent", "ÉvénementExterneDéclencheur"),
    ("TriggerGestureInfo", "InfoGesteDéclencheur"),
    ("TriggerKeystroke", "FrappeClavierDéclencheur"),
    ("TriggerModifierKeys", "TouchesSpécialesDéclencheur"),
    ("TriggerTargetPanel", "PanneauCibleDéclencheur"),
    ("ActiveModifierKeys", "TouchesSpécialesActives"),
    ("Device", "Appareil"),
    ("GuidedAccessState", "ÉtatAccèsGuidé"),
    ("HighContrastState", "EtatContrasteElevé"),
    ("RegionMonitorEvents", "EvénementsSurveillanceZone"),
    ("ScreenDepth", "ProfondeurEcran"),
    ("ScreenHeight", "HauteurEcran"),
    ("ScreenScaleFactor", "FacteurEchelleEcran"),
    ("ScreenWidth", "LargeurEcran"),
    ("SystemNICAddress", "AdresseNICSystème"),
    ("TouchKeyboardState", "EtatClavierTactile"),
    ("ConnectionAttributes", "AttributsConnexion"),
    ("ConnectionState", "EtatConnexion"),
    ("HostApplicationVersion", "VersionApplicationHôte"),
    ("HostIPAddress", "AdresseIPHôte"),
    ("HostName", "NomHôte"),
    ("MultiUserState", "EtatMultiUtilisateur"),
    ("NetworkProtocol", "ProtocoleRéseau"),
    ("NetworkType", "TypeRéseau"),
    ("SystemIPAddress", "AdresseIPSystème"),
    ("UserCount", "NombreUtilisateurs"),
    ("UUID", "UUID"),
    ("UUIDNumber", "UUIDnombre"),
];

/// Formula text `src` as the UI shows it: function names and `Get`
/// parameters in French in the French UI (CAL-01 §2.7), else unchanged
/// (🔸 the English UI keeps English names). Text, comments, variables
/// and fields (`T::Name`) are kept, and so is the stored spacing.
pub fn display(src: &str) -> String {
    if crate::i18n::french() {
        rename(src, true)
    } else {
        src.to_string()
    }
}

/// French function names in `src` back to English, for the compiler
/// (English names pass unchanged).
pub fn english(src: &str) -> String {
    rename(src, false)
}

fn function(name: &str, fr: bool, call: bool) -> Option<&'static str> {
    if call && name.to_lowercase() == if fr { "get" } else { "obtenir" } {
        return Some(if fr { "Obtenir" } else { "Get" });
    }
    let name = name.to_lowercase();
    FUNCTIONS.iter().find_map(|&(en, f, bare, _)| {
        let (from, to) = if fr { (en, f) } else { (f, en) };
        (bare != call && from.to_lowercase() == name).then_some(to)
    })
}

fn get_param(name: &str, fr: bool) -> Option<&'static str> {
    let name = name.to_lowercase();
    GET.iter().find_map(|&(en, f)| {
        let (from, to) = if fr { (en, f) } else { (f, en) };
        (from.to_lowercase() == name).then_some(to)
    })
}

fn rename(src: &str, fr: bool) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut i = 0;
    // Just after `Get (`: its parameter is renamed.
    let mut get_open = false;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        // Text literals and comments are copied.
        let end = match (ch, next) {
            ('"', _) => {
                let mut j = i + 1;
                while j < c.len() && c[j] != '"' {
                    j += if c[j] == '\\' { 2 } else { 1 };
                }
                Some(j + 1)
            }
            ('/', Some('*')) => Some(
                (i + 2..c.len())
                    .find(|&j| c[j] == '*' && c.get(j + 1) == Some(&'/'))
                    .map_or(c.len(), |j| j + 2),
            ),
            ('/', Some('/')) => Some((i..c.len()).find(|&j| c[j] == '\n').unwrap_or(c.len())),
            _ => None,
        };
        if let Some(end) = end {
            let end = end.min(c.len());
            out.extend(&c[i..end]);
            i = end;
            continue;
        }
        if !(word(ch) || ch == '$') {
            if !(ch.is_whitespace() || ch == '(') {
                get_open = false;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < c.len() && (word(c[i]) || c[i] == '$') {
            i += 1;
        }
        let w: String = c[start..i].iter().collect();
        let mut j = i;
        while j < c.len() && c[j] == ' ' {
            j += 1;
        }
        let call = c.get(j) == Some(&'(');
        let field = (start >= 2 && c[start - 1] == ':' && c[start - 2] == ':')
            || (c.get(i) == Some(&':') && c.get(i + 1) == Some(&':'));
        let to = if w.starts_with('$') || field || ch.is_ascii_digit() {
            None
        } else if get_open {
            get_param(&w, fr)
        } else {
            function(&w, fr, call)
        };
        let lw = w.to_lowercase();
        get_open = call && (lw == "get" || lw == "obtenir");
        out.push_str(to.unwrap_or(&w));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_names_both_ways() {
        let en = "Upper ( Nom ) & Get ( RecordID ) & \"Upper (\" & Random & T::Pi";
        let fr = rename(en, true);
        assert_eq!(
            fr,
            "Majuscule ( Nom ) & Obtenir ( IDEnreg ) & \"Upper (\" & Alea & T::Pi"
        );
        assert_eq!(english(&fr), en);
        assert_eq!(
            rename("If ( $a ; Round ( x ; 2 ) ) // Upper (", true),
            "Si ( $a ; Arrondi ( x ; 2 ) ) // Upper ("
        );
        assert_eq!(FUNCTIONS.len(), 230);
    }
}
