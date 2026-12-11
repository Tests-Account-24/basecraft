//! French function names (CAL-01 v1.3 §2.7): all 368 pairs verified
//! (English names typed, French ones shown), with the call templates of
//! *Spécifier le calcul*'s function list.

/// (English, the French entry of the function list: its call template).
/// The name is the template up to its first space; no parenthesis, no
/// argument (`Alea`); `{(`, an optional one (`NomsFenetres {( nomFichier )}`).
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("Char", "Caractere ( Nombre )"),
    ("Code", "Code ( Texte )"),
    ("Exact", "EstEgal ( TexteOrigine ; TexteComparaison )"),
    ("Filter", "Filtre ( TexteAFiltrer ; TexteFiltre )"),
    (
        "FilterValues",
        "ValeursFiltre ( TexteAFiltrer ; ValeursFiltre )",
    ),
    ("GetAsCSS", "ObtenirCSS ( Texte )"),
    ("GetAsNumber", "ObtenirNombre ( Texte )"),
    ("GetAsSVG", "ObtenirSVG ( Texte )"),
    ("GetAsText", "ObtenirTexte ( Données )"),
    ("GetAsURLEncoded", "ObtenirURLCodee ( Texte )"),
    (
        "GetValue",
        "ObtenirValeur ( listeDeValeurs ; numéroValeur )",
    ),
    ("Left", "Debut ( Texte ; NombreCaractères )"),
    ("LeftValues", "ValeursDebut ( Texte ; NombreValeurs )"),
    ("LeftWords", "MotsDebut ( Texte ; NombreMots )"),
    ("Length", "Longueur ( Texte )"),
    ("Lower", "Minuscule ( Texte )"),
    ("Middle", "Extrait ( Texte ; Début ; NombreCaractères )"),
    (
        "MiddleValues",
        "ValeursExtraites ( Texte ; ValeurDébut ; NombreValeurs )",
    ),
    (
        "MiddleWords",
        "MotsExtraits ( Texte ; MotDébut ; NombreMots )",
    ),
    ("PatternCount", "Occurrences ( Texte ; ChaîneRecherchée )"),
    (
        "Position",
        "Position ( Texte ; ChaîneRecherchée ; Début ; Occurrence )",
    ),
    ("Proper", "NomPropre ( Texte )"),
    ("Quote", "Citation ( Texte )"),
    (
        "Replace",
        "Remplace ( Texte ; Début ; NombreCaractères ; TexteRemplacement )",
    ),
    ("Right", "Fin ( Texte ; NombreCaractères )"),
    ("RightValues", "ValeursFin ( Texte ; NombreValeurs )"),
    ("RightWords", "MotsFin ( Texte ; NombreMots )"),
    ("SerialIncrement", "IncrementSerie ( Texte ; Incrément )"),
    (
        "SortValues",
        "SortValues ( valeurs {; typeDeDonnée ; locale } )",
    ),
    (
        "Substitute",
        "Substituer ( Texte ; ChaîneRecherche ; ChaîneRemplacement )",
    ),
    ("Trim", "SupprimerEspace ( Texte )"),
    (
        "TrimAll",
        "SupprimerTypeEspace ( Texte ; SuppressionEspaces ; SuppressionType )",
    ),
    (
        "UniqueValues",
        "UniqueValues ( valeurs {; typeDeDonnée ; locale } )",
    ),
    ("Upper", "Majuscule ( Texte )"),
    ("ValueCount", "DecompteValeurs ( Texte )"),
    ("WordCount", "NombreMots ( Texte )"),
    ("RGB", "RVB ( Rouge ; Vert ; Bleu )"),
    (
        "TextColor",
        "CouleurTexte ( Texte ; Rvb ( Rouge ; Vert ; Bleu ) )",
    ),
    (
        "TextColorRemove",
        "SupprimerCouleurTexte ( texte {; RVB  ( rouge ; vert ; bleu )} )",
    ),
    ("TextFont", "PoliceTexte ( Texte ; Police )"),
    (
        "TextFontRemove",
        "SupprimerPoliceTexte ( texte {; policeASupprimer } )",
    ),
    ("TextFormatRemove", "SupprimerFormatTexte ( texte )"),
    ("TextSize", "TailleTexte ( Texte ; TaillePolice )"),
    (
        "TextSizeRemove",
        "SupprimerTailleTexte ( texte {; tailleASupprimer } )",
    ),
    ("TextStyleAdd", "AjoutStyleTexte ( Texte ; Style )"),
    ("TextStyleRemove", "SupprimerStyleTexte ( Texte ; Styles )"),
    ("Abs", "Abs ( Nombre )"),
    ("Ceiling", "Plafond ( Nombre )"),
    ("Combination", "Combinaison ( Taille ; NombreChoix )"),
    ("Div", "Div ( Nombre ; Diviseur )"),
    ("Exp", "Exp ( Nombre )"),
    ("Factorial", "Factoriel ( Nombre {; NombreFacteurs} )"),
    ("Floor", "Plancher ( Nombre )"),
    ("Int", "Ent ( Nombre )"),
    ("Lg", "Lg ( Nombre )"),
    ("Ln", "Ln ( Nombre )"),
    ("Log", "Log ( Nombre )"),
    ("Mod", "Mod ( Nombre ; Diviseur )"),
    ("Random", "Alea"),
    ("Round", "Arrondi ( Nombre ; Décimales )"),
    ("SetPrecision", "Precision ( Expression ; Précision )"),
    ("Sign", "Signe ( Nombre )"),
    ("Sqrt", "Racine ( Nombre )"),
    ("Truncate", "Tronque ( Nombre ; Décimales )"),
    ("Acos", "Acos ( Nombre )"),
    ("Asin", "Asin ( Nombre )"),
    ("Atan", "Atan ( Nombre )"),
    ("Cos", "Cos ( AngleRadians )"),
    ("Degrees", "Degres ( AngleRadians )"),
    ("Pi", "Pi"),
    ("Radians", "Radians ( AngleDegrés )"),
    ("Sin", "Sin ( AngleRadians )"),
    ("Tan", "Tan ( AngleRadians )"),
    ("FV", "Vc ( Versement ; TauxIntérêt ; Périodes )"),
    ("NPV", "Npv ( Versement ; TauxIntérêt )"),
    ("PMT", "Remboursement ( Somme ; TauxIntérêt ; Périodes )"),
    ("PV", "Va ( Versement ; TauxIntérêt ; Périodes )"),
    ("Date", "Date ( Mois ; Jour ; Année )"),
    ("Day", "Jour ( Date )"),
    ("DayName", "NomJour ( Date )"),
    ("DayOfWeek", "JourSemaine ( Date )"),
    ("DayOfYear", "JourAnnee ( Date )"),
    ("GetAsDate", "ObtenirDate ( Texte )"),
    ("GetAsTime", "ObtenirHeure ( Texte )"),
    ("GetAsTimestamp", "ObtenirHorodatage ( Texte )"),
    ("Hour", "Heures ( Heure )"),
    ("Minute", "Minutes ( Heure )"),
    ("Month", "Mois ( Date )"),
    ("MonthName", "NomMois ( Date )"),
    ("Seconds", "Secondes ( Heure )"),
    ("Time", "Heure ( Heures ; Minutes ; Secondes )"),
    ("Timestamp", "Horodatage ( Date ; Heure )"),
    ("WeekOfYear", "SemaineAnnee ( Date )"),
    ("WeekOfYearFiscal", "SemaineExercice ( Date ; JourDépart )"),
    ("Year", "Annee ( Date )"),
    ("Average", "Moyenne ( Rubrique {; Rubrique...} )"),
    ("Count", "Decompte ( Rubrique {; Rubrique...} )"),
    ("Extend", "Multivaluee ( RubriqueNonMultivaluée )"),
    (
        "GetRepetition",
        "ObtenirRepetition ( RubriqueMultivaluée ; Nombre )",
    ),
    ("Last", "Derniere ( RubriqueMultivaluée )"),
    ("List", "Liste ( Rubrique {; Rubrique...} )"),
    ("Max", "Max ( Rubrique {; Rubrique...} )"),
    ("Min", "Min ( Rubrique {; Rubrique...} )"),
    ("StDev", "EcartType ( Rubrique {; Rubrique...} )"),
    ("StDevP", "EcartTypePop ( Rubrique {; Rubrique...} )"),
    ("Sum", "Somme ( Rubrique {; Rubrique...} )"),
    ("Variance", "Variance ( Rubrique {; Rubrique...} )"),
    ("VarianceP", "VarianceP ( Rubrique {; Rubrique...} )"),
    (
        "Case",
        "Cas ( Test1 ; Résultat1 {; Test2 ; Résultat2 ; ... ; RésultatParDéfaut} )",
    ),
    (
        "Choose",
        "Choisir ( Test ; Résultat0 {; Résultat1 ; Résultat2...} )",
    ),
    (
        "Evaluate",
        "Evaluation ( Expression {; [Rubrique1 ; Rubrique2 ;...]} )",
    ),
    ("EvaluationError", "ErreurEvaluation ( Expression )"),
    ("GetAsBoolean", "ObtenirCommeBooleen ( données )"),
    ("GetField", "ResultatRubrique ( Rubrique )"),
    (
        "GetNthRecord",
        "ObtenirEniemeEnreg ( Rubrique ; numéroEnreg )",
    ),
    (
        "GetSummary",
        "Recapitulatif ( RubriqueStatistique ; RubriqueRegroupement )",
    ),
    ("If", "Si ( Test ; Résultat1 {; Résultat2} )"),
    ("IsEmpty", "EstVide ( Rubrique )"),
    ("IsValid", "EstCorrect ( Rubrique )"),
    ("IsValidExpression", "EstExpressionValide ( Expression )"),
    (
        "Let",
        "Definir ( {[} Var1 = Expression1 {; Var2 = Expression2...]} ; Calcul )",
    ),
    (
        "Lookup",
        "ReferenceExterne ( RubriqueSource {; EchecExpression} )",
    ),
    (
        "LookupNext",
        "ReferenceExterneSuivante ( RubriqueSource ; IndicateurInférieurSupérieur )",
    ),
    ("Self", "Contenu"),
    (
        "SetRecursion",
        "DefinirRecursion ( expression ; itérationsMax )",
    ),
    (
        "While",
        "TantQue ( [ variableInitiale ] ; condition ; [ logique ] ; résultat )",
    ),
    (
        "JSONDeleteElement",
        "JSONDeleteElement ( json ; cléOuIndexOuChemin )",
    ),
    ("JSONFormatElements", "JSONFormatElements ( json )"),
    (
        "JSONGetElement",
        "JSONGetElement ( json ; cléOuIndexOuChemin )",
    ),
    (
        "JSONGetElementType",
        "JSONGetElementType ( json ; cléOuIndexOuChemin )",
    ),
    ("JSONListKeys", "JSONListKeys ( json ; cléOuIndexOuChemin )"),
    (
        "JSONListValues",
        "JSONListValues ( json ; cléOuIndexOuChemin )",
    ),
    (
        "JSONMakeArray",
        "JSONMakeArray ( listeDeValeurs ; séparateur ; type )",
    ),
    ("JSONParse", "JSONParse ( json )"),
    ("JSONParsedState", "JSONParsedState ( json )"),
    (
        "JSONSetElement",
        "JSONSetElement ( json ; cléOuIndexOuChemin ; valeur ; type )",
    ),
    (
        "Base64Decode",
        "Base64Decode ( texte {; NomFichierAvecExtension } )",
    ),
    ("Base64Encode", "Base64Encode ( données )"),
    ("Base64EncodeRFC", "Base64EncodeRFC ( NuméroRFC ; donnée )"),
    (
        "CryptAuthCode",
        "CryptAuthCode ( donnée ; algorithme ; clé )",
    ),
    ("CryptDecrypt", "CryptDecrypt ( conteneur ; clé )"),
    ("CryptDecryptBase64", "CryptDecryptBase64 ( texte ; clé )"),
    ("CryptDigest", "CryptDigest ( donnée ; algorithme )"),
    ("CryptEncrypt", "CryptEncrypt ( donnée ; clé )"),
    ("CryptEncryptBase64", "CryptEncryptBase64 ( donnée ; clé )"),
    (
        "CryptGenerateSignature",
        "CryptGenerateSignature ( données ; algorithme ; cléRSAPrivée ; motDePasseClé )",
    ),
    (
        "CryptVerifySignature",
        "CryptVerifySignature ( données ; algorithme ; cléRSAPublique ; signature )",
    ),
    (
        "GetContainerAttribute",
        "ObtenirAttributConteneur ( Rubrique ; NomAttribut )",
    ),
    ("GetHeight", "ObtenirHauteur ( Rubrique )"),
    ("GetLiveText", "ObtenirTexteEnDirect ( conteneur ; langue )"),
    (
        "GetLiveTextAsJSON",
        "ObtenirTexteEnDirectEnJSON ( conteneur ; langue )",
    ),
    ("GetTextFromPDF", "ObtenirTexteDepuisPDF ( conteneur )"),
    (
        "GetThumbnail",
        "ObtenirMiniature ( Rubrique ; largeur ; hauteur )",
    ),
    ("GetWidth", "ObtenirLargeur ( Rubrique )"),
    (
        "HexDecode",
        "HexDecode ( donnée {; nomDeFichierAvecExtension } )",
    ),
    ("HexEncode", "HexEncode ( donnée )"),
    ("ReadQRCode", "LireCodeQR ( conteneur )"),
    ("TextDecode", "TextDecode ( conteneur ; encodage )"),
    (
        "TextEncode",
        "TextEncode ( texte ; encodage ; finsDeLigne )",
    ),
    ("VerifyContainer", "VerifierConteneur ( Rubrique )"),
    (
        "BaseTableComment",
        "CommentaireTableDeBase ( nomFichier ; nomTableDeBase )",
    ),
    ("BaseTableIDs", "IDsTablesBase ( NomFichier )"),
    ("BaseTableNames", "NomsTablesBase ( NomFichier )"),
    ("DatabaseNames", "NomsBases"),
    (
        "FieldAnnotation",
        "AnnotationRubrique ( nomFichier ; nomRubrique )",
    ),
    (
        "FieldBounds",
        "TailleRubrique ( NomFichier ; NomModèle ; NomRubrique )",
    ),
    (
        "FieldComment",
        "CommentaireRubrique ( NomFichier ; NomRubrique )",
    ),
    (
        "FieldDisplayNames",
        "NomsAffichageRubrique ( nomFichier ; nomRubrique )",
    ),
    ("FieldIDs", "IDsRubriques ( NomFichier ; NomModèle )"),
    ("FieldNames", "NomsRubriques ( NomFichier ; NomModèle )"),
    (
        "FieldRepetitions",
        "ValeursRubrique ( NomFichier ; NomModèle ; NomRubrique )",
    ),
    (
        "FieldStyle",
        "StyleRubrique ( NomFichier ; NomModèle ; NomRubrique )",
    ),
    ("FieldType", "TypeRubrique ( NomFichier ; NomRubrique )"),
    (
        "GetNextSerialValue",
        "ResultatValeurSerieSuivante ( NomFichier ; NomRubrique )",
    ),
    ("LayoutIDs", "IDsModeles ( NomFichier )"),
    ("LayoutNames", "NomsModeles ( NomFichier )"),
    (
        "LayoutObjectNames",
        "NomsObjetsModeles ( NomFichier ; NomModèle )",
    ),
    ("RelationInfo", "InfosLien ( NomFichier ; NomTable )"),
    ("ScriptIDs", "IDsScripts ( NomFichier )"),
    ("ScriptNames", "NomsScripts ( NomFichier )"),
    ("TableIDs", "IDsTables ( NomFichier )"),
    ("TableNames", "NomsTables ( NomFichier )"),
    ("ValueListIDs", "IDsListesValeurs ( NomFichier )"),
    (
        "ValueListItems",
        "ElementsListeValeurs ( NomFichier ; ListeValeurs )",
    ),
    ("ValueListNames", "NomsListesValeurs ( NomFichier )"),
    ("WindowNames", "NomsFenetres {( nomFichier )}"),
    (
        "ConvertFromFileMakerPath",
        "ConvertFromFileMakerPath ( Cheminfilemaker ; format )",
    ),
    (
        "ConvertToFileMakerPath",
        "ConvertToFileMakerPath ( Cheminstandard ; format )",
    ),
    ("GetAddonInfo", "ObtenirInfoExtension ( IDExtension )"),
    ("GetBaseTableName", "ObtenirNomTableBase ( rubrique )"),
    ("GetFieldName", "ObtenirNomRubrique ( Rubrique )"),
    (
        "GetLayoutObjectAttribute",
        "ObtenirAttributObjetModele ( NomObjet ; NomAttribut {; NuméroValeur ; NuméroRangéeTableExterne} )",
    ),
    (
        "GetLayoutObjectOwnerInfo",
        "ObtenirInfoProprietaireObjetModele ( IDObjet )",
    ),
    (
        "GetPersistentData",
        "ObtenirDonnéesPersistantes ( nom ; IDInstance )",
    ),
    (
        "GetRecordIDsFromFoundSet",
        "ObtenirIDEnregistrementDansJeuTrouvé ( type { ; occurrenceTableOuTableExterne } )",
    ),
    ("LayoutObjectUUID", "UUIDObjetModele"),
    (
        "ListPersistentDataIDs",
        "ListeIDDonnéesPersistantes ( nom )",
    ),
    (
        "GetAVPlayerAttribute",
        "ObtenirAttributAVPlayer ( NomAttribut )",
    ),
    (
        "GetSensor",
        "ObtenirCapteur ( NomCapteur {; Option1 ; Option2 } )",
    ),
    ("Location", "Emplacement ( précision {; délai} )"),
    (
        "LocationValues",
        "ValeursEmplacement ( précision {; délai} )",
    ),
    (
        "RangeBeacons",
        "DetecterBeacons ( UUID {; délai; majeur; mineur} )",
    ),
    ("DayNameJ", "NomJourJ ( Date )"),
    ("Furigana", "Furigana ( texte {; option } )"),
    ("Hiragana", "Hiragana ( Texte )"),
    ("KanaHankaku", "KanaHankaku ( Texte )"),
    ("KanaZenkaku", "KanaZenkaku ( Texte )"),
    ("KanjiNumeral", "ChiffreKanji ( Texte )"),
    ("Katakana", "Katakana ( Texte )"),
    ("MonthNameJ", "NomMoisJ ( Date )"),
    (
        "NumToJText",
        "NombreVersTexteJ ( Nombre ; Séparateur ; TypeCaractère )",
    ),
    ("RomanHankaku", "RomanHankaku ( Texte )"),
    ("RomanZenkaku", "RomanZenkaku ( Texte )"),
    ("YearName", "NomAnnee ( Date ; Format )"),
    ("AddEmbeddings", "AddEmbeddings ( v1 ; v2 )"),
    (
        "ComputeModel",
        "ComputeModel ( nomModèle ; nom1 ; valeur1 {nom2; valeur2;...nomN; valeurN } )",
    ),
    ("CosineSimilarity", "CosineSimilarity ( v1 ; v2 )"),
    ("GetEmbedding", "GetEmbedding ( compte ; modèle ; entrée )"),
    (
        "GetEmbeddingAsFile",
        "GetEmbeddingAsFile ( texte {; nomDeFichierAvecExtension } )",
    ),
    ("GetEmbeddingAsText", "GetEmbeddingAsText ( données )"),
    ("GetFieldsOnLayout", "GetFieldsOnLayout ( nomModèle )"),
    ("GetModelAttributes", "GetModelAttributes ( nomModèle )"),
    (
        "GetRAGSpaceInfo",
        "GetRAGSpaceInfo ( nomCompteRAG {; IDEspace } )",
    ),
    (
        "GetTableDDL",
        "GetTableDDL ( nomsOccurrenceDeTable ; ignorerErreur )",
    ),
    ("GetTokenCount", "GetTokenCount ( texte )"),
    (
        "NormalizeEmbedding",
        "NormalizeEmbedding ( données { ; dimension } )",
    ),
    ("PredictFromModel", "PredictFromModel ( nomModèle ; v1 )"),
    ("SubtractEmbeddings", "SubtractEmbeddings ( v1 ; v2 )"),
    (
        "ExecuteSQL",
        "ExecuterSQL ( RequêteSQL ; séparateurRubrique ; séparateurLigne { ; arguments... } )",
    ),
    (
        "ExecuteSQLe",
        "ExecuterSQLe ( RequêteSQL ; séparateurRubrique ; séparateurLigne { ; arguments... } )",
    ),
];

/// `Get` parameters: (English, French), verified. `SortOrder` has none:
/// FileMaker refuses `Get ( SortOrder )` (« Ce paramètre est incorrect pour
/// la fonction OBTENIR. »).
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
    rename_map(src, false).0
}

/// [`english`] and, for each character of the result, the character of
/// `src` it comes from (a renamed word's all from its first), to bring a
/// compiler's position back to the formula typed (SCH-03 §2.7).
pub fn english_map(src: &str) -> (String, Vec<usize>) {
    rename_map(src, false)
}

fn rename(src: &str, fr: bool) -> String {
    rename_map(src, fr).0
}

/// The function list of *Spécifier le calcul* in the French UI: the 230
/// templates and `Obtenir ( <parameter> )` for the 138 `Get` parameters,
/// by name (368 entries).
pub fn templates() -> Vec<String> {
    let mut v: Vec<String> = FUNCTIONS
        .iter()
        .map(|&(_, t)| t.to_string())
        .chain(GET.iter().map(|&(_, p)| format!("Obtenir ( {p} )")))
        .collect();
    v.sort_by_key(|t| t.to_lowercase());
    v
}

/// The keywords of the calls whose arguments take them (CAL-01 v1.3 §2.7:
/// `Bold` and `Lower` verified; 🔸 the other style and lookup keywords not
/// tested, kept in English): (function, English, French).
const KEYWORDS: &[(&str, &str, &str)] = &[
    ("TextStyleAdd", "Bold", "Gras"),
    ("TextStyleRemove", "Bold", "Gras"),
    ("LookupNext", "Lower", "Inférieur"),
];

/// A template's function name, and whether it takes parentheses: `None`
/// never, `Some(false)` optionally (`{(`), `Some(true)` always.
fn name_of(template: &str) -> (&str, Option<bool>) {
    match template.split_once(' ') {
        None => (template, None),
        Some((n, rest)) => (n, Some(!rest.starts_with('{'))),
    }
}

fn function(name: &str, fr: bool, call: bool) -> Option<&'static str> {
    if call && name.to_lowercase() == if fr { "get" } else { "obtenir" } {
        return Some(if fr { "Obtenir" } else { "Get" });
    }
    let name = name.to_lowercase();
    FUNCTIONS.iter().find_map(|&(en, t)| {
        let (f, parens) = name_of(t);
        let (from, to) = if fr { (en, f) } else { (f, en) };
        let ok = match parens {
            None => !call,
            Some(always) => call || !always,
        };
        (ok && from.to_lowercase() == name).then_some(to)
    })
}

/// The function `f` (either name) takes keywords: its English name.
fn keyword_call(f: &str) -> Option<&'static str> {
    let f = f.to_lowercase();
    KEYWORDS.iter().find_map(|&(en, ..)| {
        let fr = FUNCTIONS
            .iter()
            .find(|x| x.0 == en)
            .map(|x| name_of(x.1).0)?;
        (en.to_lowercase() == f || fr.to_lowercase() == f).then_some(en)
    })
}

fn keyword(call: &str, name: &str, fr: bool) -> Option<&'static str> {
    let name = name.to_lowercase();
    KEYWORDS.iter().find_map(|&(c, en, f)| {
        let (from, to) = if fr { (en, f) } else { (f, en) };
        (c == call && from.to_lowercase() == name).then_some(to)
    })
}

fn get_param(name: &str, fr: bool) -> Option<&'static str> {
    let name = name.to_lowercase();
    GET.iter().find_map(|&(en, f)| {
        let (from, to) = if fr { (en, f) } else { (f, en) };
        (from.to_lowercase() == name).then_some(to)
    })
}

fn rename_map(src: &str, fr: bool) -> (String, Vec<usize>) {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut map = Vec::with_capacity(c.len());
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut i = 0;
    // Just after `Get (`: its parameter is renamed.
    let mut get_open = false;
    // The calls open around `i`: the keyword-taking function of each.
    let mut calls: Vec<Option<&str>> = Vec::new();
    let mut opening = None;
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
            map.extend(i..end);
            i = end;
            continue;
        }
        if !(word(ch) || ch == '$') {
            if !(ch.is_whitespace() || ch == '(') {
                get_open = false;
            }
            match ch {
                '(' => calls.push(opening.take()),
                ')' => {
                    calls.pop();
                }
                _ => {}
            }
            out.push(ch);
            map.push(i);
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
        } else if let (false, Some(Some(f))) = (call, calls.last()) {
            keyword(f, &w, fr).or_else(|| function(&w, fr, call))
        } else {
            function(&w, fr, call)
        };
        opening = if call { keyword_call(&w) } else { None };
        let lw = w.to_lowercase();
        get_open = call && (lw == "get" || lw == "obtenir");
        let to = to.unwrap_or(&w);
        out.push_str(to);
        map.extend(std::iter::repeat_n(start, to.chars().count()));
    }
    (out, map)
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
        // Keywords inside their calls only (CAL-01 v1.3 §2.7).
        let en = "TextStyleAdd ( Nom ; Bold ) & LookupNext ( F::Montant ; Lower ) & Bold";
        let fr = rename(en, true);
        assert_eq!(
            fr,
            "AjoutStyleTexte ( Nom ; Gras ) & ReferenceExterneSuivante ( F::Montant ; Inférieur ) & Bold"
        );
        assert_eq!(english(&fr), en);
        let w = "WindowNames & WindowNames ( 1 )";
        assert_eq!(rename(w, true), "NomsFenetres & NomsFenetres ( 1 )");
        let t = templates();
        assert_eq!(t.len(), 368);
        assert_eq!(
            t[..3],
            [
                "Abs ( Nombre )",
                "Acos ( Nombre )",
                "AddEmbeddings ( v1 ; v2 )"
            ]
        );
    }
}
