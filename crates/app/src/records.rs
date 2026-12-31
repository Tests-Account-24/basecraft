//! Records menu commands and the M8 dialogs: Edit › Find/Replace,
//! Records › Replace Field Contents, Omit Multiple, Modify Last Find,
//! Duplicate Record, Delete (All) Records with confirmations, File ›
//! Import Records (CSV, tab, Excel, FileMaker) with the field mapping
//! dialog, and File › Export Records with the field order dialog.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use eframe::egui;
use engine::charset::Charset;
use engine::export::Format;
use engine::replace::{Direction, FindReplace, Hit, ReplaceWith};
use fmp12::schema::FieldKind;

use crate::{App, Mode, Occ, i18n};

/// The folder import dialog's introduction (IO-06 §2.1).
const FOLDER_INTRO: &str = "You can import picture and movie files or text files from a specific folder into your database.";
/// The ODBC dialogs' longer texts (IO-05 §2.1–2.3).
const ODBC_NOTE: &str = "(You can define additional data sources by following the procedures in each ODBC driver's documentation.)";
const ODBC_LOGIN: &str = "Please enter your user name and password for the ODBC data source,";
const BUILDER_INTRO: &str = "Enter a query in the SQL Query field or use the SELECT, WHERE and ORDER BY tabs to help build an SQL query.";

/// UI strings of these dialogs: English keys, French as FileMaker 26's
/// French UI writes them; other keys go to [`i18n::tr`].
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Find/Replace…" => "Rechercher/Remplacer…",
        "Find/Replace" => "Rechercher et remplacer",
        "Find what:" => "Rechercher :",
        "Replace with:" => "Remplacer par :",
        "Direction:" => "Direction :",
        "Forward" => "Vers l'avant",
        "Backward" => "Vers l'arrière",
        "All" => "Toutes",
        "Match case" => "Respecter la casse",
        "Match whole word" => "Mot entier",
        "Search across:" => "Recherche sur :",
        "All records" => "Tous les enregistrements",
        "Current record" => "Enregistrement actif",
        "Search within:" => "Recherche dans :",
        "All fields" => "Toutes les rubriques",
        "Current field" => "Rubrique active",
        "Find Next" => "Suivant",
        "Replace & Find" => "Remplacer et rechercher",
        "Replace" => "Remplacer",
        "Replace All" => "Remplacer tout",
        "Close" => "Fermer",
        "current layout" => "modèle actif",
        "Replace Field Contents…" => "Remplacer le contenu de la rubrique…",
        "Replace Field Contents" => "Remplacer le contenu de la rubrique",
        "Field:" => "Rubrique :",
        "Replace with serial numbers:" => "Remplacer par num. de série :",
        "Initial value:" => "N° de départ :",
        "Increment by:" => "Incrément :",
        "Update serial number in Entry Options" => "Répercuter dans Options d'entrée",
        "Replace with calculated result:" => "Remplacer par le résultat du calcul :",
        "Perform auto-enter options while replacing" => {
            "Activer les options d’entrée automatique pour les rubriques"
        }
        "Specify..." => "Définir...",
        "Cancel" => "Annuler",
        "Duplicate Record" => "Dupliquer l'enregistrement",
        "Delete All Records…" => "Supprimer tous les enregistrements…",
        "Delete" => "Supprimer",
        "Delete All" => "Tout supprimer",
        "Permanently delete this ENTIRE record?" => {
            "Souhaitez-vous supprimer définitivement la TOTALITE de cet enregistrement ?"
        }
        "Permanently delete this related record?" => {
            "Souhaitez-vous supprimer définitivement cet enregistrement lié ?"
        }
        "Omit Multiple…" => "Ignorer plusieurs…",
        "Omit Multiple Records" => "Ignorer enregistrements suivants",
        "Starting with the current record," => "A partir de l'enregistrement courant,",
        "omit" => "ignorer",
        "record(s)." => "enregistrement(s).",
        "Omit" => "Ignorer",
        "Modify Last Find" => "Modifier la dernière recherche",
        "Import Records" => "Importer des enregistrements",
        "File…" => "Fichier…",
        "Import Field Mapping" => "Définir l'ordre d'importation",
        "Set the import order of the target fields." => {
            "Définissez l'ordre d'importation des rubriques cibles."
        }
        "SOURCE" => "SOURCE",
        "TARGET" => "CIBLE",
        "Current Table" => "Table active",
        "Table:" => "Table :",
        "Source fields" => "Rubriques sources",
        "Mapping" => "Mise en correspondance",
        "Target fields" => "Rubriques cibles",
        "Matching names" => "Noms correspondants",
        "Creation order" => "Ordre de création",
        // IO-04 v1.1 §2.1, §2.1a (🔸 the English of its new texts).
        "Field type" => "Type de rubrique",
        "Custom order" => "Tri perso.",
        "Use as field names" => "Utiliser comme noms de rubriques",
        "Excluded" => "Exclu",
        "Import this field" => "Importer cette rubrique",
        "Don't import this field" => "Ne pas importer cette rubrique",
        "Match records based on this field" => "Enreg. concordants en fonction de cette rubrique",
        "Manage Database..." => "Gérer la base de données...",
        "Japanese (Shift-JIS)" => "Japonais (Maj-JIS)",
        "Simplified Chinese (GB)" => "Chinois simplifié (GB)",
        "Traditional Chinese (Big-5)" => "Chinois traditionnel (Big-5)",
        "Korean (EUC-KR)" => "Coréen (EUC-KR)",
        NO_MATCH_FIELD => {
            "Vous devez indiquer au moins deux rubriques concordantes pour l'option Mettre à jour."
        }
        NO_XLS => {
            "BaseCraft ne lit pas les classeurs Excel 95-2004 (.xls). Enregistrez le classeur au format .xlsx."
        }
        "Add" => "Ajouter",
        "Update" => "Mettre à jour",
        "Add new records" => {
            "Ajouter les données sources provenant des rubriques sélectionnées sous forme de nouveaux enregistrements dans la table cible."
        }
        "Update matching records in the found set when match fields are equal" => {
            "Mettre à jour les rubriques sélectionnées dans le jeu d'enregistrements trouvés de la cible avec les données sources lorsque les rubriques sources sont identiques."
        }
        "Replace the found set's data in record order" => {
            "Remplacer les rubriques sélectionnées dans le jeu d'enregistrements trouvés de la cible par les données sources dans l'ordre des enregistrements actifs."
        }
        "Add remaining data as new records" => "Ajouter données restantes en tant que nouv. enreg.",
        "Perform auto-enter options while importing" => {
            "Activer les options d'entrée automatique pour les rubriques pendant l'importation"
        }
        "Import" => "Importer",
        "Record" => "Enregistrement",
        "Don't import" => "Ne pas importer",
        "From source file" => "Depuis le fichier source",
        "of" => "sur",
        "Import Summary" => "Récapitulatif de l'importation",
        "New Table" => "Nouvelle table",
        "There is no column to import: the table is not created." => {
            "Il n'y a aucune colonne à importer : la table n'est pas créée."
        }
        engine::import::TOO_MANY_REPETITIONS => {
            "Une valeur source compte plus de 32000 répétitions, plus qu'un fichier ne peut en stocker : rien n'est importé."
        }
        "Total records added / updated:" => "Total des enregistrements ajoutés/mis à jour :",
        "Total records skipped due to errors:" => {
            "Total des enregistrements ignorés en raison d'erreurs :"
        }
        UNREAD_FILES => "Fichiers conteneurs non importés car conservés hors du fichier source :",
        "Export Records…" => "Exporter des enregistrements…",
        // IO-02 §2.1, §2.5 (🔸 the English).
        "Excel Options" => "Options Excel",
        "\"Save Records as Excel\" Options" => {
            "\"Sauvegarder les enregistrements sous forme de fichier Excel\" Options"
        }
        EXCEL_NAMES => "Utiliser noms de rub. en noms de col. pour 1re ligne",
        "Worksheet:" => "Feuille de calcul :",
        "Subject:" => "Objet :",
        "Author:" => "Auteur :",
        "Save:" => "Enregistrer :",
        "Records being browsed" => "Enregistrements en cours d'utilisation",
        "Specify Field Order for Export" => "Ordre d'exportation des rubriques",
        "Select and move fields to export. To group data, select the fields to group by before moving other fields." => {
            "Sélectionnez et déplacez les rubriques à exporter. Si vous souhaitez regrouper des données, sélectionnez les rubriques d'après lesquelles le regroupement sera effectué avant de déplacer les autres rubriques."
        }
        "Current Layout" => "Modèle actif",
        "Field export order" => "Ordre d’exportation des rubriques",
        "Move" => "Ajouter",
        "Move All" => "Tout ajouter",
        "Clear All" => "Tout effacer",
        "Group by" => "Grouper par",
        "(Unsorted)" => "(Non triées)",
        "Options" => "Options",
        "Apply current layout's data formatting" => "Formater selon le modèle actif",
        "Type:" => "Type :",
        "Export" => "Exporter",
        "Comma-Separated Values" => "Valeurs séparées par des virgules",
        "Tab-Separated Values" => "Valeurs séparées par des tabulations",
        "Excel Workbooks" => "Classeur Excel",
        "HTML Table" => "Tableau HTML",
        "XML" => "XML",
        "Merge" => "Mailing",
        "Character set:" => "Jeu de caractères :",
        "Character set for the source file:" => "Jeu de caractères pour le fichier source :",
        "Field delimiter for the source file:" => "Délimiteur de rubrique pour le fichier source :",
        "Comma" => "Virgule",
        "Semicolon" => "Point-virgule",
        "Other:" => "Autre :",
        "Data" => "Données",
        "Last order" => "Ordre précédent",
        "Import Options" => "Options d'importation",
        "Examples: serial number, creation timestamp, modification timestamp, lookups." => {
            "Exemples : numéro de série, horodatage de création, horodatage de modification, références externes."
        }
        "Keep external container storage" => "Conserver le stockage des conteneurs externes",
        "Preserve numbers as exact text in Text fields" => {
            "Préserver les numéros en tant que texte exact dans les rubriques Texte"
        }
        "Repeating fields:" => "Rubriques multivaluées :",
        "Continue…" => "Continuer…",
        "Execute" => "Exécuter",
        "Field delimiter:" => "Séparateur de rubriques :",
        "File Type" => "Type de fichier",
        "Folder Location" => "Emplacement du dossier",
        "Folder of Files Import Options" => "Options d'importation de dossiers",
        FOLDER_INTRO => {
            "Vous pouvez importer des fichiers image et vidéo ou des fichiers texte d'un dossier spécifique dans votre base de données."
        }
        "<Not specified>" => "<Non défini>",
        "folder not found" => "dossier introuvable",
        "Folder…" => "Dossier…",
        "Import only a reference to each file" => {
            "Importer uniquement une référence à chaque fichier"
        }
        "Include all enclosed folders" => "Inclure les sous-dossiers",
        "Keep values in the original record" => {
            "Conserver les valeurs dans l'enregistrement d'origine"
        }
        "Output file character set:" => "Jeu de caractères :",
        "Picture and movie files" => "Fichiers image et vidéo",
        "Space" => "Espace",
        "Specify…" => "Indiquer…",
        "Split values into separate records" => {
            "Répartir les valeurs dans des enregistrements distincts"
        }
        "Tab" => "Tabulation",
        "Text files" => "Fichiers texte",
        "XML Data Source…" => "Source de données XML…",
        "Specify XML and XSL Options" => "Définir les options XML et XSL",
        "Specify XML Data Source" => "Définir la source des données XML",
        "Use XSL style sheet" => "Utiliser la feuille de style XSL",
        "XML data source of the HTTP request" => "Source de données XML de la requête HTTP",
        "XSLT source of the HTTP request" => "Source XSLT de la requête HTTP",
        "HTTP request:" => "Requête HTTP :",
        "File" => "Fichier",
        "Continue..." => "Continuer...",
        "ODBC Data Source…" => "Source de données ODBC…",
        // IO-05 §2.1–2.3.
        "Select ODBC Data Source" => "Sélectionner la source des données ODBC",
        "Select one of the data sources configured on your computer." => {
            "Sélectionnez l'une des sources de données configurées sur votre ordinateur."
        }
        "Data Source Name" => "Nom de la source de données",
        "Driver" => "Pilote",
        ODBC_NOTE => {
            "(Vous pouvez définir des sources de données supplémentaires en suivant les procédures décrites dans la documentation de chaque pilote ODBC.)"
        }
        "Connect to" => "Connecter à",
        ODBC_LOGIN => {
            "Veuillez entrer votre nom d'utilisateur et votre mot de passe pour la source de données ODBC,"
        }
        "User:" => "Utilisateur :",
        "Password:" => "Mot de passe :",
        "Save user name and password" => "Enregistrer le nom de l'utilisateur et le mot de passe",
        "SQL Query Builder for" => "Générateur de requête SQL pour",
        BUILDER_INTRO => {
            "Saisissez une requête dans la rubrique Requête SQL ou utilisez les onglets SELECT, WHERE et ORDER BY pour vous aider dans la formulation d'une requête SQL."
        }
        "SQL Query" => "Requête SQL",
        "Insert into SQL Query" => "Insérer dans la requête SQL",
        "Clear Query" => "Effacer la requête",
        "Tables" => "Tables",
        "Columns" => "Colonnes",
        "Table.Column" => "Table.Colonne",
        "Operator" => "Opérateur",
        "Column" => "Colonne",
        "Value" => "Valeur",
        "contains" => "contient",
        "begins with" => "commence par",
        "ends with" => "finit par",
        "between" => "entre",
        "is empty" => "vide",
        "is not empty" => "non vide",
        "Show only selected columns" => "Afficher uniquement les colonnes sélectionnées",
        "» Add »" => "» Ajouter »",
        "Clear" => "Effacer",
        "Add All" => "Ajouter tout",
        "Order By" => "Trier par",
        "Ascending" => "Croissant",
        "Descending" => "Décroissant",
        "Connecting…" => "Connexion…",
        "Running query…" => "Exécution de la requête…",
        "The query stopped." => "La requête s'est interrompue.",
        other => i18n::tr(other),
    }
}

/// How a source column is imported (the symbol between the two lists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrow {
    /// → import the column into the target field.
    Import,
    /// = match records on this field (update matching records).
    Match,
    /// — do not import the column.
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    /// Update existing records in the found set (row i → record i).
    Replace,
    /// Update matching records (match fields).
    Update,
}

/// What the source's first record is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FirstRecord {
    Names,
    Data,
    /// Neither imported nor the names.
    Excluded,
}

impl FirstRecord {
    const ALL: [(FirstRecord, &str); 3] = [
        (FirstRecord::Names, "Use as field names"),
        (FirstRecord::Data, "Data"),
        (FirstRecord::Excluded, "Excluded"),
    ];
}

/// The order of the target fields; the source's columns take them in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrange {
    Matching,
    /// As in the last import into this occurrence since the file was
    /// opened; 🔸 the creation order when there was none.
    Last,
    Creation,
    Name,
    Type,
    /// As the user mapped them.
    Custom,
}

impl Arrange {
    const ALL: [(Arrange, &str); 6] = [
        (Arrange::Matching, "Matching names"),
        (Arrange::Last, "Last order"),
        (Arrange::Creation, "Creation order"),
        (Arrange::Name, "Name"),
        (Arrange::Type, "Field type"),
        (Arrange::Custom, "Custom order"),
    ];
}

/// An entry of the target-table menu.
enum Target {
    Occurrence(Occ),
    New,
    ManageDatabase,
}

/// The source character sets, in FileMaker's order; `Err`: one BaseCraft
/// cannot read, shown greyed.
const SOURCE_CHARSETS: [Result<Charset, &str>; 10] = [
    Ok(Charset::WindowsAnsi),
    Ok(Charset::Ascii),
    Ok(Charset::MacRoman),
    Ok(Charset::Utf16),
    Ok(Charset::Utf16Mac),
    Ok(Charset::Utf8),
    Err("Japanese (Shift-JIS)"),
    Err("Simplified Chinese (GB)"),
    Err("Traditional Chinese (Big-5)"),
    Err("Korean (EUC-KR)"),
];

/// The import summary's line for container files the source only refers to.
const UNREAD_FILES: &str =
    "Container files not imported because they are kept outside the source file:";

const NO_MATCH_FIELD: &str = "You must specify at least two matching fields for the Update option.";
const NO_XLS: &str =
    "BaseCraft cannot read Excel 95-2004 workbooks (.xls). Save the workbook as .xlsx.";

/// The open dialog's types (IO-04 §2.1a), French and English names; its
/// *Classeur Excel 95-2004* is left out: BaseCraft does not read them.
#[cfg(not(target_arch = "wasm32"))]
const IMPORT_TYPES: [(&str, &str, &[&str]); 7] = [
    ("Tout format", "All formats", &["*"]),
    ("FileMaker", "FileMaker", &["fmp12"]),
    (
        "Valeurs séparées par un caractère personnalisé",
        "Custom-Separated Values",
        &["tab", "txt"],
    ),
    (
        "Valeurs séparées par des virgules",
        "Comma-Separated Values",
        &["csv", "txt"],
    ),
    ("Mailing", "Merge", &["mer"]),
    ("Classeur Excel", "Excel Workbooks", &["xlsx", "xlsm"]),
    ("dBase", "dBase", &["dbf"]),
];

#[derive(Clone)]
struct Import {
    name: String,
    format: Format,
    /// FileMaker source: its tables (name, rows with a field-name row).
    tables: Vec<engine::import::SourceTable>,
    src_table: usize,
    rows: Vec<Vec<String>>,
    /// Excel source: the names of its sheets, and the one read.
    sheets: Vec<String>,
    sheet: usize,
    first: FirstRecord,
    order: Arrange,
    /// The occurrence imported into: the layout's until another is picked.
    to: Option<Occ>,
    /// Manage Database is open over the dialog.
    managing: bool,
    /// The target is a new table; `targets` are then column numbers.
    new_table: bool,
    /// The new table's fields, one per source column ([`App::arrange`]).
    new_names: Vec<String>,
    /// Per source column: target field and arrow.
    targets: Vec<Option<u32>>,
    arrows: Vec<Arrow>,
    action: Action,
    add_remaining: bool,
    auto_enter: bool,
    /// The target fields whose auto-enter options are left out (IO-04
    /// §2.1a, *Rubriques à saisie auto*).
    auto_off: BTreeSet<u32>,
    /// Source record shown (0-based, the field names row not counted).
    sample: usize,
    /// The source file, read again when the character set or delimiter changes.
    bytes: Vec<u8>,
    charset: Charset,
    /// Field delimiter of a text source (None: the format's own).
    delimiter: Option<char>,
    /// *Autre :* chosen for the delimiter.
    other: bool,
    /// The text cells of an Excel source.
    text_cells: engine::import::TextCells,
    /// "Split values into separate records" (repeating values).
    split: bool,
    /// A folder import's embedded pictures (IO-06).
    pictures: BTreeMap<usize, (String, Vec<u8>)>,
    /// A folder import's files of the other kind (error 700 after).
    skipped_files: usize,
    /// An ODBC query's result (IO-05 §2.4).
    odbc: bool,
    /// Opened by a full-access script's step ([`App::elevated`]).
    elevated: bool,
}

impl Import {
    /// The arrangement for a target just chosen: a source with field names
    /// by those (🔸 FileMaker opens on the last order).
    fn default_order(&self) -> Arrange {
        match self.first {
            FirstRecord::Names => Arrange::Matching,
            _ => Arrange::Last,
        }
    }

    /// The new table's name: the source's (a FileMaker source's table, a
    /// file's name without its extension, a folder, a data source).
    fn table_name(&self) -> &str {
        if let Some(t) = self.tables.get(self.src_table) {
            return &t.name;
        }
        let n = self.name.rsplit(['/', '\\']).next().unwrap_or("");
        match n.rsplit_once('.') {
            // Not a folder's or a data source's dot.
            Some((stem, ext)) if Format::from_name(ext).is_some() && !stem.is_empty() => stem,
            _ => n,
        }
    }

    /// Column `i` of the new table: text (🔸 the type), with the
    /// repetitions the source holds (empty ones at the end left out; more
    /// than a file can store: `engine::import` refuses the import); a
    /// folder's pictures and a FileMaker source's files are containers.
    fn new_field(&self, i: usize, name: &str) -> fmp12::schema_edit::FieldSpec {
        use fmp12::schema::DataType;
        let pictures = self.bytes.is_empty()
            && self.rows.first().is_some_and(|r| {
                r.iter()
                    .eq(fmstore::folderimport::PICTURE_SOURCES.iter().copied())
            });
        let ty = match i {
            0 | 3 if pictures => DataType::Container,
            _ if (self.tables.get(self.src_table))
                .is_some_and(|t| t.containers.keys().any(|k| k.1 == i)) =>
            {
                DataType::Container
            }
            _ => DataType::Text,
        };
        let mut f = fmp12::schema_edit::FieldSpec::new(name, ty);
        if !self.split {
            let reps = |r: &Vec<String>| {
                let v = r.get(i).map_or("", |s| s);
                let v = v.trim_end_matches(engine::export::GROUP_SEPARATOR);
                v.split(engine::export::GROUP_SEPARATOR).count()
            };
            let first = usize::from(self.first != FirstRecord::Data);
            let rows = self.rows.iter().skip(first);
            let n = rows.map(reps).max().unwrap_or(1);
            f.storage.repetitions = u16::try_from(n).unwrap_or(u16::MAX);
        }
        f
    }
}

/// Specify XML and XSL Options: the XML source and the style sheet, each
/// a file path or an HTTP URL.
#[derive(Default)]
struct XmlDialog {
    xml: String,
    /// The source is an HTTP request (typed), not a file.
    xml_http: bool,
    use_xsl: bool,
    xsl: String,
    xsl_http: bool,
    /// As [`Import::elevated`].
    elevated: bool,
}

/// Import Records › ODBC Data Source (IO-05 §2.1–2.3): the data source,
/// the account, then the SQL query builder. The password is only passed
/// to the driver; it goes with the dialog.
#[derive(Default)]
struct OdbcDialog {
    /// The system's data sources: name and driver.
    dsns: Vec<(String, String)>,
    dsn: String,
    /// *Continuer…* was pressed: the account is asked.
    login: bool,
    user: String,
    password: String,
    /// « Enregistrer le nom de l'utilisateur et le mot de passe » (🔸 what
    /// it keeps: nothing here).
    save: bool,
    /// The source's tables and their columns: the builder shows.
    catalog: Option<Catalog>,
    sql: String,
    b: Builder,
    /// *OK*: connecting and listing the tables on a worker thread.
    loading: Option<Running<Catalog>>,
    /// *Exécuter*: the query running on a worker thread.
    running: Option<Running<Vec<Vec<String>>>>,
    /// As [`Import::elevated`].
    elevated: bool,
}

type Catalog = Vec<(String, Vec<String>)>;

/// The SQL query builder's tabs (IO-05 §2.3).
#[derive(Default)]
struct Builder {
    /// 0 SELECT, 1 WHERE, 2 ORDER BY.
    tab: u8,
    /// SELECT: the table and the column picked.
    table: usize,
    column: Option<usize>,
    /// WHERE: the column, the operator ([`OPERATORS`]), the operand.
    lhs: (usize, usize),
    op: usize,
    by_column: bool,
    rhs: (usize, usize),
    values: (String, String),
    or: bool,
    only_selected: bool,
    /// ORDER BY: the column picked, the sort list, *Décroissant*.
    pick: Option<String>,
    order: Vec<(String, bool)>,
    descending: bool,
}

/// The WHERE tab's operators; `None`: not observed (IO-05 🔸), written
/// by analogy here.
const OPERATORS: [(&str, Option<fmstore::odbcimport::Op>); 12] = {
    use fmstore::odbcimport::Op::*;
    [
        ("=", Some(Eq)),
        ("<>", Some(Ne)),
        ("<", Some(Lt)),
        (">", Some(Gt)),
        ("<=", Some(Le)),
        (">=", Some(Ge)),
        ("contains", Some(Contains)),
        ("begins with", Some(BeginsWith)),
        ("ends with", None),
        ("between", Some(Between)),
        ("is empty", Some(Empty)),
        ("is not empty", None),
    ]
};

/// A job on a worker thread (at once in the browser, which has no
/// threads). Dropping it abandons the result; the thread may still finish.
struct Running<T>(std::sync::mpsc::Receiver<Result<T, String>>);

impl<T: Send + 'static> Running<T> {
    fn start(job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let run = move || drop(tx.send(job()));
        // A thread that cannot start drops `tx`: `poll` reports it.
        #[cfg(not(target_arch = "wasm32"))]
        drop(std::thread::Builder::new().name("odbc".into()).spawn(run));
        #[cfg(target_arch = "wasm32")]
        run();
        Running(rx)
    }

    /// The result once the job is done.
    fn poll(&self) -> Option<Result<T, String>> {
        use std::sync::mpsc::TryRecvError;
        match self.0.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(t("The query stopped.").into())),
        }
    }
}

/// Folder of Files Import Options (IO-06 §2.1).
struct FolderDialog {
    path: Option<std::path::PathBuf>,
    options: fmstore::textio::FolderOptions,
}

pub(crate) const EXCEL_NAMES: &str = "Use field names as column names in first row";

/// The *Options Excel* (IO-02 §2.1, §2.5), asked once the file is named.
pub(crate) struct ExcelDialog {
    /// What Export Records writes; `None`: Save Records as Excel.
    export: Option<Export>,
    /// The file chosen (empty in the browser, which asks when it is made).
    path: std::path::PathBuf,
    pub(crate) options: engine::export::Excel,
    /// *Enregistrement actif* (Save Records as Excel).
    current: bool,
    /// *Définir…*: the text it gives, its calculation, the editor's
    /// occurrence and search.
    calc: Option<(usize, String, u32, String)>,
}

pub(crate) struct Export {
    format: Format,
    /// The *Options Excel*.
    excel: engine::export::Excel,
    /// Export order: (table occurrence, field, the sort field G of a
    /// « summary by G »).
    fields: Vec<(u32, u32, Option<u32>)>,
    /// Field selected in the left list.
    pick: Option<(u32, u32)>,
    /// The layout's occurrence.
    to: u32,
    /// The other occurrences related to it, by whatever path.
    related: Vec<u32>,
    /// Occurrence whose fields the left list shows (0: the fields on the
    /// layout).
    browse: u32,
    formatted: bool,
    /// Sort fields to group by.
    group: Vec<bool>,
    /// Output file character set.
    charset: Charset,
    /// The current layout (its id), whose field formats apply.
    layout: u32,
    /// As [`Import::elevated`].
    elevated: bool,
}

struct FindDialog {
    q: FindReplace,
    dir: Direction,
    current_only: bool,
    current_field: bool,
    last: Option<Hit>,
    /// Where `last` is: the occurrence, the record's id and the object
    /// entered when it was found.
    last_at: Option<(Occ, u32, Option<u64>)>,
    status: String,
    /// « Rechercher » has had the focus once (VIS-18 opens with it).
    focused: bool,
    /// APP-12 §2.2: the dialog is shown. Closed, its texts and direction
    /// stay for the next opening, in every mode (v1.2 §2.6: not Match
    /// Case and Whole Word).
    shown: bool,
    /// A search has run: Find Again and Replace & Find Again are enabled
    /// (APP-12 §2.1).
    searched: bool,
    /// Replace All asks first (APP-12 v1.1 §2.5).
    confirm_all: bool,
}

impl FindDialog {
    /// APP-12 §2.2: empty texts and the defaults on the first opening.
    fn new() -> Self {
        FindDialog {
            q: FindReplace::default(),
            // VIS-18: « Vers l'avant » on opening.
            dir: Direction::Forward,
            current_only: false,
            current_field: false,
            last: None,
            last_at: None,
            status: String::new(),
            focused: false,
            shown: false,
            searched: false,
            confirm_all: false,
        }
    }
}

pub(crate) struct ReplaceContents {
    /// Occurrence and field.
    field: Option<(u32, u32)>,
    /// The repetition the cursor is in.
    rep: u32,
    pub(crate) kind: u8,
    value: String,
    /// Why there is no value to replace with (the error code): no record
    /// shows one (a portal's empty last row), or the account may not see it.
    no_value: Option<u32>,
    initial: String,
    increment: String,
    update: bool,
    pub(crate) calc: String,
    auto_enter: bool,
    /// *Définir…*'s calculation dialog: its table occurrence and search.
    calc_edit: Option<(u32, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Delete,
    DeleteAll,
    Relookup,
}

/// A file picked for import (asynchronous in the browser).
type Picked = Rc<RefCell<Option<(String, Vec<u8>)>>>;

#[derive(Default)]
pub struct Dialogs {
    find: Option<FindDialog>,
    pub(crate) replace: Option<ReplaceContents>,
    import: Option<Import>,
    /// The last imports' mappings by target occurrence (« Last order »),
    /// until the file closes.
    last_import: BTreeMap<Occ, Vec<(Option<u32>, Arrow)>>,
    folder: Option<FolderDialog>,
    xml: Option<XmlDialog>,
    odbc: Option<OdbcDialog>,
    pub(crate) export: Option<Export>,
    pub(crate) excel: Option<ExcelDialog>,
    /// Omit Multiple's count; whether it was selected on opening.
    pub(crate) omit: Option<(String, bool)>,
    confirm: Option<Confirm>,
    picked: Picked,
    /// Field object that last had the focus (Current field, Replace Field Contents).
    pub focus: Option<u64>,
    /// The portal row worked in: its portal's occurrence, table and
    /// record id, and the portal's object id; kept while the portal shows
    /// it.
    pub portal_row: Option<(u32, u32, u32, u64)>,
    /// The portal row of the field entered this frame, active once the
    /// field left has run its OnObjectExit.
    pub entered_row: Option<(u32, u32, u32, u64)>,
    /// The repetition of the field in [`Self::focus`] last entered.
    pub focus_rep: u32,
    /// What was typed in portal rows' fields that have no related record
    /// (LAY-02 §2.12), by editor: gone with the commit.
    pub drafts: std::collections::HashMap<egui::Id, String>,
    /// Related records changed or added since the layout's record was
    /// opened: they are committed and reverted with it.
    pub lines: Vec<Line>,
    /// Related records deleted through a portal row since then, by table,
    /// as they were before: Revert Record brings them back.
    pub removed: Vec<(u32, engine::Record)>,
    /// Portals scrolled: by layout, portal object and list row, the
    /// parent record, the rows scrolled past, and the rows to scroll to
    /// once the field being edited in it is left.
    pub portal_scroll: BTreeMap<(u32, u64, usize), Scrolled>,
}

type Scrolled = (Option<usize>, f32, Option<f32>);

/// A related record of [`Dialogs::lines`]: its table, its id, and its
/// values before the change (`None`: it was added).
pub type Line = (u32, u32, Option<engine::Record>);

fn lines_id() -> egui::Id {
    egui::Id::NULL.with("bc_lines")
}

/// While drawing: related record `rec` of table `t` was added (`was`
/// `None`) or changed; its first note is the one that counts. Another
/// file's are followed by [`engine::Database::foreign_pending`].
pub(crate) fn note_line(
    ctx: &egui::Context,
    d: &engine::Database,
    line: (u32, usize),
    was: Option<engine::Record>,
) {
    if fmp12::graph::external_source(line.0).is_some() {
        return;
    }
    let Some(r) = d.table(line.0).and_then(|t| t.records.get(line.1)) else {
        return;
    };
    let line = (line.0, r.id, was);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Line>>(lines_id())
            .push(line);
    });
}

/// The index of record `id` in table `t`.
pub(crate) fn index_of(d: &engine::Database, t: u32, id: u32) -> Option<usize> {
    d.table(t)?.records.iter().position(|r| r.id == id)
}

/// The question of Relookup Field Contents, the menu command and the step
/// (SCR-13 v1.6).
fn relookup_text(field: &str, n: usize) -> String {
    if i18n::french() {
        format!(
            "Dans les {n} enregistrements en cours d'utilisation, copier des nouvelles valeurs pour chaque rubrique comportant une référence externe basée sur la rubrique “{field}” ?"
        )
    } else {
        script::relookup_question(field, n)
    }
}

/// `msg` with the buttons `ok` and Cancel: whether the user agreed, once he
/// answered.
fn confirm_alert(
    ctx: &egui::Context,
    key: &'static str,
    msg: &str,
    ok: &'static str,
) -> Option<bool> {
    // VIS-55: 367 × 172 px, Supprimer 70 px and Annuler 60 px.
    let done = crate::wpf::alert(
        ctx,
        key,
        [367.0, 172.0],
        (msg, [61.0, 41.0]),
        None,
        &[
            (ok, [218.0, 139.0, 70.0, 22.0]),
            (t("Cancel"), [296.0, 139.0, 60.0, 22.0]),
        ],
    );
    done.map(|i| i == 0)
}

fn format_name(f: Format) -> &'static str {
    match f {
        Format::Csv => t("Comma-Separated Values"),
        Format::Tab => t("Tab-Separated Values"),
        Format::Xlsx => t("Excel Workbooks"),
        Format::Html => t("HTML Table"),
        Format::Xml => t("XML"),
        Format::Merge => t("Merge"),
        Format::Json => "JSON",
        Format::Dbf => "DBF",
        Format::Fmp12 => "FileMaker Pro",
    }
}

/// The types Export Records writes, in FileMaker's order (IO-02 §2.1).
const EXPORT_FORMATS: [Format; 8] = [
    Format::Tab,
    Format::Csv,
    Format::Dbf,
    Format::Merge,
    Format::Html,
    Format::Fmp12,
    Format::Xml,
    Format::Xlsx,
];

fn extension(f: Format) -> &'static str {
    match f {
        Format::Csv => "csv",
        Format::Tab => "tab",
        Format::Xlsx => "xlsx",
        Format::Html => "htm",
        Format::Xml => "xml",
        Format::Merge => "mer",
        Format::Json => "json",
        Format::Dbf => "dbf",
        Format::Fmp12 => "fmp12",
    }
}

/// Whether some of `doomed` ([`engine::Database::doomed_records`]) are
/// other files' records.
fn in_other_files(doomed: &[(u32, usize, u32)]) -> bool {
    let other = |d: &(u32, usize, u32)| fmp12::graph::external_source(d.0).is_some();
    doomed.iter().any(other)
}

impl App {
    /// The fields of the layout's own record on the layout, in the layout's
    /// tab order (APP-12 §2.3), then the others in layout order (top to
    /// bottom, left to right): what Find/Replace searches.
    fn layout_fields(&self) -> Vec<u32> {
        let (Some(d), Some(own)) = (self.doc.as_ref(), self.occ()) else {
            return Vec::new();
        };
        let Some(l) = d.layouts.get(self.layout) else {
            return Vec::new();
        };
        let mut objs: Vec<_> = l
            .objects
            .iter()
            .filter(|o| o.kind == 1)
            .filter_map(|o| {
                let (to, f, _) = o.field?;
                let b = l.absolute(o);
                let tab = l.tab_order.iter().position(|x| *x == o.id);
                ((to & 0xFFF) as u32 == own.0).then_some((
                    tab.unwrap_or(usize::MAX),
                    b.top,
                    b.left,
                    f as u32,
                ))
            })
            .collect();
        objs.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
        });
        let mut out: Vec<u32> = Vec::new();
        for (_, _, _, f) in objs {
            if !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }

    /// Field of the field object that last had the focus.
    pub(crate) fn focused_field(&self) -> Option<u32> {
        self.focused_field_ref().map(|(_, f)| f)
    }

    /// The active field when it is one of the layout's own records; `None`
    /// for a related one, whose id means another field there.
    fn focused_own_field(&self) -> Option<u32> {
        let (to, f) = self.focused_field_ref()?;
        let lto = self.occ()?.0;
        let db = &self.doc.as_ref()?.db;
        let table = |to| db.table_of(to).map(|t| t.id);
        let own = to == lto || table(to) == table(lto) && !db.is_related(lto, to);
        own.then_some(f)
    }

    /// The active field object's occurrence and field.
    fn focused_field_ref(&self) -> Option<(u32, u32)> {
        let d = self.doc.as_ref()?;
        let o = d
            .layouts
            .get(self.layout)?
            .objects
            .iter()
            .find(|o| Some(o.id) == self.m8.focus)?;
        let (to, f, _) = o.field?;
        Some(((to & 0xFFF) as u32, f as u32))
    }

    /// Records › Relookup Field Contents: asks first, then does what the
    /// Relookup Field Contents step does on the found set.
    pub(crate) fn ask_relookup(&mut self) {
        if self.commit_then(Self::ask_relookup) && self.focused_field().is_some() {
            self.m8.confirm = Some(Confirm::Relookup);
        }
    }

    /// The step's engine path (`db.relookup`) for the active field, when
    /// it is a field of the layout's table.
    /// ponytail: a related field (portal) does nothing, as the step
    /// refuses it; FileMaker's behaviour there is not checked.
    fn relookup(&mut self) {
        let (Some(table), Some(f)) = (self.table(), self.focused_own_field()) else {
            return;
        };
        let Some(o) = self.occ() else { return };
        let found = self.found(o).clone();
        let Some(d) = self.doc.as_mut() else { return };
        if d.db.foreign(table).is_some() {
            self.bulk_foreign(table, &found, true, |db| db.relookup(table, &found, f));
            return;
        }
        d.db.relookup(table, &found, f);
        self.dirty = true;
    }

    /// Record ids of every found set, to rebuild them after deletions.
    pub(crate) fn found_ids(&self) -> BTreeMap<crate::Occ, Vec<u32>> {
        let Some(d) = self.doc.as_ref() else {
            return BTreeMap::new();
        };
        self.found
            .iter()
            .filter_map(|(o, f)| {
                let tbl = d.db.table_of(o.0)?;
                Some((
                    *o,
                    f.iter()
                        .filter_map(|&r| tbl.records.get(r).map(|x| x.id))
                        .collect(),
                ))
            })
            .collect()
    }

    pub(crate) fn restore_found(&mut self, ids: BTreeMap<crate::Occ, Vec<u32>>) {
        let Some(d) = self.doc.as_ref() else { return };
        for (o, list) in ids {
            let Some(tbl) = d.db.table_of(o.0) else {
                continue;
            };
            let idx: BTreeMap<u32, usize> = tbl
                .records
                .iter()
                .enumerate()
                .map(|(i, r)| (r.id, i))
                .collect();
            let f: Vec<usize> = list.iter().filter_map(|id| idx.get(id).copied()).collect();
            // The current record stays, or the one after it is current.
            let pos = self.current.get(&o).copied().unwrap_or(0);
            let before = list.iter().take(pos).filter(|id| idx.contains_key(id));
            let pos = before.count().min(f.len().saturating_sub(1));
            self.current.insert(o, pos);
            self.found.insert(o, f);
        }
    }

    /// The record being edited, the one just made and the one Revert Record
    /// gives back, by table and record id: indexes move when records go.
    pub(crate) fn open_ids(&self) -> [Option<(u32, u32)>; 3] {
        let snapshot = self.m5.snapshot.as_ref().map(|s| (s.0, s.1));
        [self.editing, self.created, snapshot].map(|at| {
            let (t, r) = at?;
            let d = self.doc.as_ref()?;
            Some((t, d.db.table(t)?.records.get(r)?.id))
        })
    }

    /// The records of [`Self::open_ids`] where they are now; one that is
    /// gone is open no more.
    pub(crate) fn find_open(&mut self, ids: [Option<(u32, u32)>; 3]) {
        let Some(d) = self.doc.as_ref() else { return };
        let [editing, created, snapshot] = ids.map(|x| {
            let (t, id) = x?;
            Some((t, index_of(&d.db, t, id)?))
        });
        (self.editing, self.created) = (editing, created);
        self.m5.snapshot =
            (self.m5.snapshot.take().zip(snapshot)).map(|((.., rec), (t, r))| (t, r, rec));
    }

    /// After drawing: the related records changed join [`Dialogs::lines`].
    pub(crate) fn take_lines(&mut self, ctx: &egui::Context) {
        let new: Vec<Line> = ctx.data_mut(|d| d.remove_temp(lines_id()).unwrap_or_default());
        for l in new {
            if !self.m8.lines.iter().any(|x| (x.0, x.1) == (l.0, l.1)) {
                self.m8.lines.push(l);
            }
        }
    }

    /// The related records made and not committed, by the user or by a
    /// script that ended: portals show them whatever their filter.
    pub(crate) fn publish_made(&mut self) {
        let mut made: Vec<(u32, u32)> = (self.m8.lines.iter())
            .filter(|l| l.2.is_none())
            .map(|l| (l.0, l.1))
            .collect();
        let Some(d) = self.doc.as_mut() else { return };
        if let Some(e) = &self.engine {
            made.extend(e.related_made(&d.db));
        }
        d.db.windows.made = made;
    }

    /// The related records open with the layout's: table, index, added.
    pub(crate) fn open_lines(&self) -> Vec<(u32, usize, bool)> {
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        let lines = self.m8.lines.iter();
        lines
            .filter_map(|(t, id, was)| Some((*t, index_of(&d.db, *t, *id)?, was.is_none())))
            .collect()
    }

    /// Reverts the related records changed with the layout's record (the
    /// added ones go) and, when `new` is a record just made, removes it:
    /// SCR-14 §2. Serial numbers given stay used (REC-06 §2.1).
    pub(crate) fn revert_lines(&mut self, new: Option<(u32, usize)>) {
        let ids = self.found_ids();
        let open = self.open_ids();
        let mut removed = Vec::new();
        let lines = std::mem::take(&mut self.m8.lines);
        let Some(d) = self.doc.as_mut() else { return };
        let new = new.and_then(|(t, r)| Some((t, d.db.table(t)?.records.get(r)?.id, None)));
        for (t, id, was) in lines.into_iter().chain(new) {
            let Some(i) = index_of(&d.db, t, id) else {
                continue;
            };
            d.db.release(t, i);
            match was {
                Some(was) => {
                    if let Some(tb) = d.db.table_mut(t, i) {
                        tb.records[i] = was;
                    }
                }
                None => {
                    let gone = d.db.remove_records(t, &[i], false);
                    removed.extend(script::by_table(&gone));
                }
            }
        }
        for (t, del) in removed {
            self.back_windows_forget(t, &del);
        }
        self.find_open(open);
        self.restore_found(ids);
        self.put_back();
    }

    /// The related records of [`Dialogs::removed`] come back.
    fn put_back(&mut self) {
        let mut tables: BTreeMap<u32, Vec<engine::Record>> = BTreeMap::new();
        for (t, r) in std::mem::take(&mut self.m8.removed) {
            tables.entry(t).or_default().push(r);
        }
        let open = self.open_ids();
        for (t, records) in tables {
            let Some(d) = self.doc.as_mut() else { return };
            let ids = |d: &engine::Database| -> Vec<u32> {
                let t = d.table(t).map(|t| t.records.iter().map(|r| r.id));
                t.into_iter().flatten().collect()
            };
            let was = ids(&d.db);
            d.db.restore_records(t, records);
            let m = script::Moved::new(&was, &ids(&d.db));
            self.back_windows_moved(t, &m);
            self.found_moved(t, &m);
        }
        self.find_open(open);
    }

    /// Table `t`'s records moved: the found sets of its occurrences follow.
    pub(crate) fn found_moved(&mut self, t: u32, m: &script::Moved) {
        let Some(d) = self.doc.as_ref() else { return };
        for (o, f) in &mut self.found {
            if d.db.table_of(o.0).is_some_and(|x| x.id == t) {
                let sorted = self.sorted.get(o) == Some(&true);
                m.found_set(f, self.current.entry(*o).or_default(), sorted);
            }
        }
    }

    /// Delete Record on a portal row's record `r` of table `t`: part of the
    /// edit of the layout's record, which Revert Record undoes (FileMaker
    /// 26).
    pub(crate) fn delete_row(&mut self, t: u32, r: usize) {
        let ids = self.record_ids(t, &[r]);
        let again = move |a: &mut App| {
            if let [r] = a.records_with(t, &ids)[..] {
                a.delete_row(t, r);
            }
        };
        if !self.reach(t, &[r], again) {
            return;
        }
        let was = self.editing;
        if self.editing.is_none() {
            self.editing = self.layout_record();
        }
        let lines = self.m8.lines.clone();
        let gone = self.remove_records(t, &[r]);
        if gone.is_none() {
            self.editing = was;
        }
        for (t, rec) in gone.unwrap_or_default() {
            match lines.iter().find(|l| (l.0, l.1) == (t, rec.id)) {
                // Added in this edit: gone for good.
                Some((.., None)) => {}
                Some((.., Some(was))) => self.m8.removed.push((t, was.clone())),
                None => self.m8.removed.push((t, rec)),
            }
        }
        // A master-detail row's record was the layout's own.
        if self.editing.is_none() {
            self.m8.removed.clear();
        }
    }

    /// Deletes records (indexes into the current table) and the related
    /// records their relationships delete; found sets keep the rest.
    pub(crate) fn delete_records(&mut self, records: &[usize]) {
        if let Some(t) = self.table() {
            self.delete_from(t, records);
        }
    }

    /// [`Self::delete_records`] of table `t`.
    pub(crate) fn delete_from(&mut self, t: u32, records: &[usize]) {
        let ids = self.record_ids(t, records);
        let again = move |a: &mut App| {
            let records = a.records_with(t, &ids);
            a.delete_from(t, &records);
        };
        if !self.reach(t, records, again) {
            return;
        }
        // OnWindowTransaction reads the records before they go.
        let may = self.deletable(t, records);
        let queued = self.trigger_queue.len();
        if !may.is_empty() {
            self.window_transaction("Deleted", t, &may);
        }
        if self.remove_records(t, records).is_none() {
            self.trigger_queue.truncate(queued);
        }
    }

    /// Those of `records` the account may delete.
    fn deletable(&self, t: u32, records: &[usize]) -> Vec<usize> {
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        d.db.deletable(t, records)
    }

    /// The record being edited was deleted: the related records changed
    /// with it that stay are committed alone, and no later record's Revert
    /// takes them. An invalid one, with no record left to go back to for
    /// its alert, gets its values back.
    pub(crate) fn settle_lines(&mut self) {
        if self.editing.is_some() || self.created.is_some() {
            return;
        }
        self.m8.removed.clear();
        if self.foreign_pending() {
            self.commit_foreign();
        }
        if self.m8.lines.is_empty() {
            return;
        }
        for (t, i, new) in self.open_lines() {
            let Some(d) = self.doc.as_mut() else { return };
            if !d.db.validate_commit(t, i, new, true).is_empty() {
                continue;
            }
            if new {
                d.db.assign_serials(t, i, engine::When::Commit);
            } else {
                d.db.commit_record(t, i);
            }
            let id = d.db.table(t).and_then(|x| Some(x.records.get(i)?.id));
            self.m8.lines.retain(|l| (l.0, Some(l.1)) != (t, id));
            self.committed(t);
        }
        self.revert_lines(None);
    }

    /// Not all of `records` of `t` can be deleted: the alert.
    fn delete_refused(&mut self, t: u32, records: &[usize]) {
        let Some(d) = self.doc.as_mut() else { return };
        let code = d.db.delete_error(t, records);
        let own = |r: &usize| d.db.can(engine::Action::Delete, t, Some(*r));
        let chain = d.db.chain(t, records).unwrap_or_default();
        let text = if code == engine::TABLES_MISSING {
            crate::external_ui::missing_tables()
        } else if code == engine::NO_CRITERION {
            crate::external_ui::no_criterion()
        } else if records.iter().all(own) && in_other_files(&chain) {
            crate::external_ui::chain_denied()
        } else {
            d.db.access.denied = Some(code);
            return;
        };
        self.messages.push((String::new(), text.into()));
    }

    /// Why `doomed`, some of them in other files, cannot all go now: a
    /// record open in another window, or this file is read-only.
    fn chain_busy(&mut self, doomed: &[(u32, usize, u32)]) -> bool {
        if self.chain_elsewhere(doomed) {
            return true;
        }
        let own = |d: &(u32, usize, u32)| fmp12::graph::external_source(d.0).is_none();
        let why = (self.external.own_read_only()).filter(|_| doomed.iter().any(own));
        let busy = why.is_some();
        self.messages.extend(why.map(|text| (String::new(), text)));
        busy
    }

    /// Removes the records of `t` the account may delete, with what their
    /// relationships delete; every window's found sets keep the rest. This
    /// file's records gone, by table; `None` when none went anywhere.
    pub(crate) fn remove_records(
        &mut self,
        t: u32,
        records: &[usize],
    ) -> Option<Vec<(u32, engine::Record)>> {
        let may = self.deletable(t, records);
        if may.len() < records.len() {
            self.delete_refused(t, records);
        }
        let doomed = self.doc.as_mut()?.db.doomed_records(t, &may, true);
        if doomed.is_empty() {
            return None;
        }
        if in_other_files(&doomed) {
            if self.chain_busy(&doomed) {
                return None;
            }
            // The other files' go first: refused, nothing goes. They wait
            // for the commit when the record being edited stays.
            let open = self.open_ids();
            let stays = (self.editing).is_some_and(|e| !doomed.iter().any(|d| (d.0, d.1) == e));
            let db = &mut self.doc.as_mut()?.db;
            let (was, at) = (db.external.clone(), script::foreign_ids(db));
            let ok = db.delete_doomed_foreign(&doomed).is_some();
            // With this file, when records of its go too.
            let own = |d: &(u32, usize, u32)| fmp12::graph::external_source(d.0).is_none();
            let gone = doomed.iter().any(own).then_some(&doomed[..]);
            if !ok || !stays && !self.commit_files(gone) {
                self.doc.as_mut()?.db.external = was;
                // Nothing of a record of another file is left to revert.
                if fmp12::graph::external_source(t).is_some()
                    && let Some((text, _)) = self.alert.take()
                {
                    self.messages.push((String::new(), text));
                }
                return None;
            }
            // No window's found set follows before that.
            self.foreign_moved(at, open);
        } else if self.chain_elsewhere(&doomed) {
            return None;
        }
        let (ids, open) = (self.found_ids(), self.open_ids());
        let gone = self.doc.as_mut()?.db.take_doomed(&doomed);
        let at: Vec<_> = gone.iter().map(|(t, r, x)| (*t, *r, x.id)).collect();
        for (t, del) in script::by_table(&at) {
            self.back_windows_forget(t, &del);
        }
        self.find_open(open);
        self.restore_found(ids);
        self.settle_lines();
        self.dirty |= !gone.is_empty();
        Some(gone.into_iter().map(|(t, _, x)| (t, x)).collect())
    }

    /// Records › Delete Record…: asks first, as FileMaker does. With a
    /// portal row selected in a portal whose « Autoriser la suppression »
    /// is off (LAY-02 §2.6, 15.3 `0x04`) it is the parent record's
    /// question and the parent record that goes (APP-07 v1.1 §2.4).
    pub fn confirm_delete(&mut self) {
        self.m8.confirm = Some(Confirm::Delete);
    }

    /// The selected portal row's portal disallows deletion.
    pub(crate) fn portal_row_locked(&self) -> bool {
        use fmp12::layouts::portal_flags as pf;
        let Some((.., portal)) = self.m8.portal_row else {
            return false;
        };
        let Some(l) = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout)) else {
            return false;
        };
        l.objects
            .iter()
            .find(|o| o.id == portal)
            .is_some_and(|o| o.portal_flags & pf::ALLOW_DELETE == 0)
    }

    /// Records › Duplicate Record: the copy follows the original in the found set.
    pub fn duplicate_record(&mut self) {
        if self.duplicate_row() || !self.commit_then(Self::duplicate_record) {
            return;
        }
        let (Some(t), Some(src)) = (self.table(), self.current_record()) else {
            return;
        };
        let Some(r) = self
            .doc
            .as_mut()
            .and_then(|d| d.db.duplicate_record(t, src))
        else {
            return;
        };
        let Some(o) = self.occ() else { return };
        let pos = self.current.get(&o).copied().unwrap_or(0);
        let at = (pos + 1).min(self.found(o).len());
        self.join_sets(o, t, r, at);
        // A new record: its serials on commit come at its commit (N08).
        self.created = Some((t, r));
        self.changed(t);
        self.fire(fmp12::triggers::event::RECORD_LOAD);
    }

    /// Duplicate Record with a portal row active: its record is the one
    /// duplicated, as part of the layout's record's edit (FileMaker 26's
    /// step). Not in a master-detail portal, whose row is that record.
    fn duplicate_row(&mut self) -> bool {
        let what = t("Duplicate Record");
        let (Some((to, _, _, portal)), Some((t, r))) = (self.m8.portal_row, self.portal_row())
        else {
            return false;
        };
        let at = self.layout_record();
        if at.is_some_and(|x| x.0 != t) && self.remote_refuses(what) {
            return true;
        }
        let Some(d) = self.doc.as_mut().filter(|_| at.is_some_and(|x| x.0 != t)) else {
            return false;
        };
        let Some(copy) = d.db.duplicate_record(t, r) else {
            return true;
        };
        let id = d.db.table(t).and_then(|x| x.records.get(copy));
        let Some(id) = id.map(|x| x.id) else {
            return true;
        };
        // Another file's record is pending there.
        if fmp12::graph::external_source(t).is_none() {
            self.m8.lines.push((t, id, None));
        }
        self.editing = self.editing.or(at);
        self.m8.portal_row = Some((to, t, id, portal));
        self.changed(t);
        true
    }

    /// Records › Omit Multiple: omits `n` records from the current one.
    /// `Err(max)`: `n` is over the `max` records left, none is omitted
    /// (FND-05 §2.2).
    fn omit_multiple(&mut self, n: usize) -> Result<(), usize> {
        let Some(o) = self.occ() else { return Ok(()) };
        let again = move |a: &mut Self| {
            let _ = a.omit_multiple(n);
        };
        if n == 0 || !self.commit_then(again) {
            return Ok(());
        }
        let mut pos = self.current.get(&o).copied().unwrap_or(0);
        engine::omit(self.found(o), &mut pos, n)?;
        self.current.insert(o, pos);
        self.unsort_empty(o);
        Ok(())
    }

    /// Records › Modify Last Find: Find mode with the last find's requests.
    pub fn modify_last_find(&mut self) {
        if self.requests.is_empty() {
            self.enter_find();
            return;
        }
        if !self.commit_then(Self::modify_last_find) || !self.mode_exit(Self::modify_last_find) {
            return;
        }
        self.mode = Some(Mode::Find);
        self.req = 0;
        (self.request, self.omit) = self.requests[0].clone();
        self.mark_request();
        self.fire(fmp12::triggers::event::MODE_ENTER);
    }

    /// Records › Delete Record… (`all`: Delete All Records…): asks first.
    pub(crate) fn ask_delete(&mut self, all: bool) {
        if all {
            self.m8.confirm = Some(Confirm::DeleteAll);
        } else {
            self.confirm_delete();
        }
    }

    /// Records › Omit Multiple…
    pub(crate) fn ask_omit_multiple(&mut self) {
        self.m8.omit = Some(("1".into(), false));
    }

    /// File › Import Records › Folder…
    pub(crate) fn ask_import_folder(&mut self) {
        self.m8.folder = Some(FolderDialog {
            path: None,
            options: Default::default(),
        });
    }

    /// Edit › Find/Replace › Find/Replace…: the dialog with the texts and
    /// options last used in the session (APP-12 §2.2).
    pub(crate) fn open_find_replace(&mut self) {
        let st = self.m8.find.get_or_insert_with(FindDialog::new);
        if !st.shown {
            st.shown = true;
            st.focused = false;
            // APP-12 v1.2 §2.6: the texts stay for the session; Match Case
            // and Whole Word are off again at every opening.
            st.q.match_case = false;
            st.q.whole_word = false;
        }
    }

    /// Find Again and Replace & Find Again are enabled: a search has run
    /// in the session (APP-12 §2.1).
    pub(crate) fn find_searched(&self) -> bool {
        self.m8.find.as_ref().is_some_and(|f| f.searched)
    }

    /// Edit › Find/Replace › Find Again (`replace`: Replace & Find Again):
    /// the last search from the current selection, with the dialog's
    /// texts and options, without opening it (APP-12 §2.3).
    pub(crate) fn find_again(&mut self, ctx: &egui::Context, replace: bool) {
        let Some(mut st) = self.m8.find.take() else {
            return;
        };
        self.find_replace_do(ctx, &mut st, u8::from(replace));
        self.m8.find = Some(st);
    }

    /// Edit › Find/Replace › Find Selected: the selected text becomes the
    /// dialog's *Rechercher*; *Remplacer par* is kept (APP-12 §2.3).
    pub(crate) fn find_selected(&mut self) {
        let Some((.., range, v)) = self.boxed_selection().filter(|x| !x.1.is_empty()) else {
            return;
        };
        let st = self.m8.find.get_or_insert_with(FindDialog::new);
        st.q.find = v[range].to_string();
    }

    /// The selection of the field being edited: the field, its bytes and
    /// the text they are in, the edit box's.
    fn boxed_selection(&self) -> Option<(script::FieldKey, Range<usize>, String)> {
        let at @ (t, r, key) = self.menu_state.field?.record?;
        let sel = self.menu_state.selection?;
        let [a, b] = sel.sorted_cursors().map(|c| c.index.0);
        let db = &self.doc.as_ref()?.db;
        let v = db.edit_text(t, key, db.table(t)?.raw(r, key)?);
        let byte = |c: usize| v.char_indices().nth(c).map_or(v.len(), |(b, _)| b);
        Some((at, byte(a)..byte(b), v))
    }

    /// The selection of the field being edited as a match position in
    /// `records` (its first repetition only).
    fn selection_hit(&self, t0: u32, records: &[usize]) -> Option<Hit> {
        let ((t, r, key), range, _) = self.boxed_selection()?;
        if t != t0 || key >> 16 != 0 {
            return None;
        }
        Some(Hit {
            pos: records.iter().position(|x| *x == r)?,
            field: key,
            range,
        })
    }

    /// Whether a match in `field` of `record` can be replaced: a normal
    /// field the account may modify.
    pub(crate) fn modifiable(&self, t: u32, record: usize, field: u32) -> bool {
        self.doc.as_ref().is_some_and(|d| {
            d.db.table(t)
                .and_then(|x| x.field(field))
                .is_some_and(|f| f.kind == FieldKind::Normal)
                && d.db.can_edit_field(t, record, field)
                && !d.db.entry_prohibited(t, field)
        })
    }

    /// APP-12 §2.3: the match selected in its field, which is entered (a
    /// field that cannot be modified is not: the keyboard leaves the field
    /// being edited, so the next search starts from the match).
    fn select_match(&mut self, ctx: &egui::Context, t: u32, record: usize, h: &Hit) {
        if let Some(f) = crate::toolbar::last_focus(ctx) {
            ctx.memory_mut(|m| m.surrender_focus(f.id));
        }
        self.menu_state.field = None;
        self.menu_state.selection = None;
        let obj = self.doc.as_ref().and_then(|d| {
            let l = d.layouts.get(self.layout)?;
            let on = |id: u64| {
                l.objects.iter().find(|o| {
                    o.id == id
                        && o.kind == 1
                        && o.field.is_some_and(|(to, f, _)| {
                            f as u32 == h.field
                                && d.db.table_of((to & 0xFFF) as u32).map(|x| x.id) == Some(t)
                        })
                })
            };
            l.tab_order
                .iter()
                .find_map(|id| on(*id))
                .or_else(|| l.objects.iter().find_map(|o| on(o.id)))
                .map(|o| o.id)
        });
        let Some(obj) = obj.filter(|_| self.modifiable(t, record, h.field)) else {
            return;
        };
        let Some(v) = self
            .doc
            .as_ref()
            .map(|d| engine::replace::text_of(&d.db, t, record, h.field, false))
        else {
            return;
        };
        let chars = |b: usize| v[..b.min(v.len())].chars().count();
        let sel = (obj, record, chars(h.range.start), chars(h.range.end));
        ctx.data_mut(|d| d.insert_temp(crate::objects::select_id(), sel));
    }

    pub(crate) fn open_replace_contents(&mut self) {
        if !self.commit_then(Self::open_replace_contents) {
            return;
        }
        let Some(lto) = self.occ().map(|o| o.0) else {
            return;
        };
        let field = (self.focused_field_ref())
            .or_else(|| Some((lto, self.layout_fields().first().copied()?)));
        let rep = (self.m8.focus.filter(|_| self.focused_field_ref().is_some()))
            .map_or(1, |_| self.m8.focus_rep.max(1));
        // What the field shows: in a portal, the active row's.
        let (record, row) = (self.current_record(), self.seen_row());
        let shown = |(to, f): (u32, u32)| -> Option<Result<String, u32>> {
            let db = &mut self.doc.as_mut()?.db;
            // (A global field's is the table's, not in the record.)
            let global = db.table_of(to)?.is_global(f);
            db.windows.portal_row = row;
            let r = record.and_then(|r| db.field_record(lto, r, to));
            db.windows.portal_row = None;
            let (t, r) = (db.table_of(to)?, r.or(global.then_some(0))?);
            let v = || t.raw(r, engine::rep_key(f, rep)).cloned();
            let seen = db.can_see(t.id, r, f);
            Some(
                seen.then(|| v().unwrap_or_default())
                    .ok_or(engine::FIELD_DENIED),
            )
        };
        // As the step: 101, where it would empty the field everywhere.
        let value = field.and_then(shown).unwrap_or(Err(101));
        let no_value = value.as_ref().err().copied();
        let value = value.unwrap_or_default();
        self.m8.replace = Some(ReplaceContents {
            field,
            rep,
            kind: 0,
            value,
            no_value,
            initial: "1".into(),
            increment: "1".into(),
            update: false,
            calc: String::new(),
            auto_enter: true,
            calc_edit: None,
        });
    }

    pub(crate) fn open_export(&mut self) {
        if !self.commit_then(Self::open_export) {
            return;
        }
        // The privilege set's "Allow exporting".
        if self.doc.as_ref().is_some_and(|d| !d.db.can_export()) {
            return self.deny();
        }
        let Some(d) = self.doc.as_ref() else { return };
        let Some(l) = d.layouts.get(self.layout) else {
            return;
        };
        let to = (l.table_occurrence & 0xFFF) as u32;
        let layout = l.id;
        let group = vec![false; self.current_sort().len()];
        let all = d.db.occurrences.iter().map(|o| o.id);
        let related = all.filter(|&o| o != to && d.db.is_related(to, o)).collect();
        self.m8.export = Some(Export {
            format: Format::Csv,
            excel: Default::default(),
            fields: Vec::new(),
            pick: None,
            to,
            related,
            browse: 0,
            formatted: false,
            group,
            // IO-01 §2.1.
            charset: Charset::WindowsAnsi,
            layout,
            elevated: self.is_elevated(),
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_import_file(&mut self, _ctx: &egui::Context) {
        let mut dlg = rfd::FileDialog::new();
        for (fr, en, ext) in IMPORT_TYPES {
            dlg = dlg.add_filter(if i18n::french() { fr } else { en }, ext);
        }
        let Some(p) = crate::launch::pick_file(dlg) else {
            return;
        };
        match fmstore::session::read_path(&p) {
            Ok(b) => {
                let name = p
                    .file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                self.start_import(name, b);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_import_file(&mut self, ctx: &egui::Context) {
        let slot = self.m8.picked.clone();
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(h) = rfd::AsyncFileDialog::new()
                .add_filter(
                    "BaseCraft",
                    &[
                        "csv", "tab", "txt", "tsv", "mer", "xlsx", "xml", "dbf", "fmp12",
                    ],
                )
                .pick_file()
                .await
            {
                let data = h.read().await;
                *slot.borrow_mut() = Some((h.file_name(), data));
                ctx.request_repaint();
            }
        });
    }

    /// Reads an import source and opens the field mapping dialog.
    pub fn start_import(&mut self, name: String, bytes: Vec<u8>) {
        let Some(d) = self.doc.as_ref() else { return };
        if name.to_ascii_lowercase().ends_with(".xls") {
            let msg = t(NO_XLS).to_string();
            self.messages.push((t("Import Records").to_string(), msg));
            return;
        }
        let fmp = name.to_ascii_lowercase().ends_with(".fmp12");
        let mut text_cells = Default::default();
        let mut charset = Charset::Utf8;
        let (format, tables, rows) = if fmp {
            match engine::import::fmp12_source(&bytes, &d.db.locale) {
                Ok(tables) => {
                    let rows = tables.first().map(|x| x.rows.clone()).unwrap_or_default();
                    (Format::Tab, tables, rows)
                }
                Err(e) if e == engine::DENIED_MESSAGE => return self.deny(),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        } else {
            let format = Format::from_name(&name)
                .filter(|f| *f != Format::Fmp12)
                .unwrap_or(match bytes.starts_with(b"PK\x03\x04") {
                    // A workbook under another name (`.xlsm`).
                    true => Format::Xlsx,
                    false => Format::Csv,
                });
            if matches!(format, Format::Csv | Format::Tab | Format::Merge) {
                charset = engine::charset::detect(&bytes);
            }
            let read = match format {
                Format::Xlsx => engine::import::xlsx_cells(&bytes, None).map(|(rows, texts)| {
                    text_cells = texts;
                    rows
                }),
                _ => engine::import::read_rows_in(format, &bytes, charset, None),
            };
            match read {
                Ok(rows) => (format, Vec::new(), rows),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        };
        // Formats that retain field names.
        let header = fmp || matches!(format, Format::Merge | Format::Xml | Format::Dbf);
        self.open_mapping(name, format, tables, rows, header, bytes, BTreeMap::new());
        if let Some(imp) = self.m8.import.as_mut() {
            imp.charset = charset;
            imp.text_cells = text_cells;
        }
    }

    /// Opens the field mapping dialog for rows read from a source.
    #[allow(clippy::too_many_arguments)]
    fn open_mapping(
        &mut self,
        name: String,
        format: Format,
        tables: Vec<engine::import::SourceTable>,
        rows: Vec<Vec<String>>,
        header: bool,
        bytes: Vec<u8>,
        pictures: BTreeMap<usize, (String, Vec<u8>)>,
    ) {
        let mut imp = Import {
            name,
            format,
            tables,
            src_table: 0,
            rows,
            sheets: match format {
                Format::Xlsx => fmstore::xlsx::sheet_names(&bytes),
                _ => Vec::new(),
            },
            sheet: 0,
            first: match header {
                true => FirstRecord::Names,
                false => FirstRecord::Data,
            },
            order: Arrange::Last,
            to: self.occ(),
            managing: false,
            new_table: false,
            new_names: Vec::new(),
            targets: Vec::new(),
            arrows: Vec::new(),
            action: Action::Add,
            add_remaining: false,
            auto_enter: true,
            auto_off: BTreeSet::new(),
            sample: 0,
            bytes,
            charset: Charset::Utf8,
            delimiter: None,
            other: false,
            text_cells: Default::default(),
            split: false,
            pictures,
            skipped_files: 0,
            odbc: false,
            elevated: self.is_elevated(),
        };
        let order = imp.default_order();
        self.arrange(&mut imp, order);
        self.m8.import = Some(imp);
    }

    /// « Options d'importation de dossiers » at VIS-65's rectangles (IO-06
    /// §2.1), a 465 × 328 px WPF dialog: the folder, subfolders, pictures
    /// (by reference, checked by default) or text files; Continue lists
    /// the folder and opens the mapping.
    fn folder_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, INK_OFF, at};
        let Some(mut fd) = self.m8.folder.take() else {
            return;
        };
        let fr = i18n::french();
        let l = |a: &'static str, b: &'static str| if fr { a } else { b };
        let mut done = None;
        let title = t("Folder of Files Import Options");
        let shut = wpf::dialog(ctx, "m8_folder", title, [465.0, 328.0], |ui| {
            let o = wpf::origin(ui);
            let (intro, shown) = if fr {
                (
                    "Vous pouvez importer des fichiers image et vidéo ou des fichiers texte d'un dossier spécifique dans votre base de données. Définissez les rubriques à importer dans la boîte de dialogue suivante.",
                    "Vous pouvez importer des fichiers image et vidéo ou des fichiers texte d'un dossier\nspécifique dans votre base de données. Définissez les rubriques à importer dans la\nboîte de dialogue suivante.",
                )
            } else {
                let s = "You can import picture and movie files or text files from a specific folder into your database. Specify the fields to import into in the next dialog.";
                (s, s)
            };
            wpf::para_lines(ui, at(o, [11.0, 34.0, 432.0, 45.0]), intro, shown);
            let g = l("Emplacement du dossier :", "Folder Location:");
            wpf::group(ui, o, [11.0, 91.0, 445.0, 80.0], g, wpf::BG);
            let def = at(o, [20.0, 116.0, 75.0, 22.0]);
            #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
            let pick = wpf::button(ui, def, l("Définir...", "Specify..."), true, false);
            #[cfg(not(target_arch = "wasm32"))]
            if pick.clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                fd.path = Some(p);
            }
            let path = at(o, [101.0, 120.0, 342.0, 18.0]);
            match &fd.path {
                Some(p) => {
                    let s = p.display().to_string();
                    wpf::text_in(ui, path, &s, &s, INK);
                }
                None => {
                    let s = t("<Not specified>");
                    wpf::text_in(ui, path, s, s, INK_OFF);
                }
            }
            let sub = t("Include all enclosed folders");
            wpf::check(ui, o, 20.0, 148.0, sub, &mut fd.options.subfolders, true);
            let g = l("Type de fichier", "File Type");
            wpf::group(ui, o, [11.0, 177.0, 445.0, 140.0], g, wpf::BG);
            let pics = fd.options.pictures;
            let r = at(o, [20.0, 198.0, 140.0, 14.0]);
            if wpf::radio_in(ui, r, t("Picture and movie files"), pics, true) {
                fd.options.pictures = true;
            }
            let r = at(o, [37.0, 218.0, 352.0, 15.0]);
            let by_ref = t("Import only a reference to each file");
            wpf::check_in(ui, r, by_ref, true, &mut fd.options.by_reference, pics);
            let (s, shown) = if fr {
                (
                    "Limite la taille de votre base de données. Toutefois, si vous renommez, déplacez ou supprimez le fichier, l'image ou le film ne s'affichera pas.",
                    "Limite la taille de votre base de données. Toutefois, si vous renommez,\ndéplacez ou supprimez le fichier, l'image ou le film ne s'affichera pas.",
                )
            } else {
                let s = "Limits the size of your database. However, if you rename, move or delete the file, the picture or movie will not display.";
                (s, s)
            };
            wpf::para_lines(ui, at(o, [57.0, 238.0, 370.0, 30.0]), s, shown);
            let r = at(o, [20.0, 278.0, 87.0, 14.0]);
            if wpf::radio_in(ui, r, t("Text files"), !pics, true) {
                fd.options.pictures = false;
            }
            let s = l(
                "Le texte de chaque fichier est importé dans des enregistrements distincts.",
                "The text of each file is imported into separate records.",
            );
            wpf::text_in(ui, at(o, [39.0, 295.0, 384.0, 15.0]), s, s, INK);
            let ok = fd.path.is_some();
            let r = at(o, [299.0, 327.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Continuer...", "Continue..."), ok, ok).clicked() {
                done = Some(true);
            }
            let r = at(o, [381.0, 327.0, 75.0, 22.0]);
            if wpf::button(ui, r, t("Cancel"), true, false).clicked() {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match (done, fd.path.clone()) {
            (None, _) => self.m8.folder = Some(fd),
            (Some(true), Some(p)) => {
                self.start_folder_import(&fmstore::runtime::RealFs, &p, fd.options);
            }
            _ => {}
        }
    }

    /// Lists folder `dir` (`fmstore::folderimport`) and opens the field
    /// mapping, source field *n* on the *n*-th field; 100 and 708 alert.
    pub fn start_folder_import(
        &mut self,
        fs: &dyn fmstore::runtime::FileSystem,
        dir: &std::path::Path,
        o: fmstore::textio::FolderOptions,
    ) {
        match engine::import::read_folder(fs, dir, o) {
            Ok(src) => {
                let name = dir.file_name().unwrap_or_default();
                self.open_folder_mapping(name.to_string_lossy().into_owned(), src);
            }
            Err(fmstore::folderimport::NONE_FOUND) => {
                let msg = fmstore::folderimport::NONE_FOUND_ALERT.to_string();
                self.messages.push((t("Import Records").to_string(), msg));
            }
            Err(_) => self.error = Some(format!("{}: {}", dir.display(), t("folder not found"))),
        }
    }

    /// The field mapping of a folder already listed.
    pub(crate) fn open_folder_mapping(&mut self, name: String, src: engine::import::FolderSource) {
        self.open_mapping(
            name,
            Format::Tab,
            Vec::new(),
            src.rows,
            true,
            Vec::new(),
            src.pictures,
        );
        if let Some(mut imp) = self.m8.import.take() {
            self.arrange(&mut imp, Arrange::Creation);
            imp.skipped_files = src.skipped;
            self.m8.import = Some(imp);
        }
    }

    /// Import Records › XML Data Source… (also the script step with an XML
    /// source, filled with the step's XML and style sheet).
    pub(crate) fn open_xml_import(&mut self, stored: Option<(String, Option<String>)>) {
        let (xml, xsl) = stored.unwrap_or_default();
        let http = |s: &str| s.contains("://");
        self.m8.xml = Some(XmlDialog {
            // VIS-71 §4: with nothing stored, on *Requête HTTP*.
            xml_http: xml.is_empty() || http(&xml),
            xml: self.local_source(&xml),
            use_xsl: xsl.is_some(),
            xsl_http: xsl.as_deref().is_some_and(http),
            xsl: xsl.map(|x| self.local_source(&x)).unwrap_or_default(),
            elevated: self.is_elevated(),
        });
    }

    /// Import Records › ODBC Data Source… (also the script step with an
    /// ODBC source: its DSN, account and query).
    pub(crate) fn open_odbc_import(&mut self, stored: Option<(String, String, String, String)>) {
        match engine::odbc::data_sources() {
            Ok(dsns) => {
                let (dsn, user, password, sql) = stored.unwrap_or_else(|| {
                    let first = dsns.first().map(|d| d.0.clone()).unwrap_or_default();
                    (first, String::new(), String::new(), String::new())
                });
                self.m8.odbc = Some(OdbcDialog {
                    dsns,
                    dsn,
                    user,
                    password,
                    sql,
                    elevated: self.is_elevated(),
                    ..Default::default()
                })
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// The ODBC dialogs in turn (IO-05 §2.1–2.3): « Sélectionner la
    /// source des données ODBC », « Connecter à "<DSN>" », then the SQL
    /// query builder; *Exécuter* runs the query and opens the field
    /// mapping (§2.4).
    fn odbc_ui(&mut self, ctx: &egui::Context) {
        let Some(mut od) = self.m8.odbc.take() else {
            return;
        };
        let modal = |ui_fn: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Modal::new(egui::Id::NULL.with("m8_odbc")).show(ctx, |ui| {
                ui.set_max_width(560.0);
                ui_fn(ui)
            });
        };
        // A job on its thread: a spinner, and Cancel back to the dialog.
        let busy = |label: &str| {
            let mut cancel = false;
            modal(&mut |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            cancel
        };
        if let Some(job) = &od.loading {
            match job.poll() {
                Some(Ok(c)) => od.catalog = Some(c),
                Some(Err(e)) => self.error = Some(e),
                None if busy(t("Connecting…")) => {}
                None => {
                    self.m8.odbc = Some(od);
                    return;
                }
            }
            od.loading = None;
        }
        if let Some(job) = &od.running {
            match job.poll() {
                Some(Ok(rows)) => {
                    let name = od.dsn.clone();
                    self.open_mapping(
                        name,
                        Format::Tab,
                        Vec::new(),
                        rows,
                        true,
                        Vec::new(),
                        BTreeMap::new(),
                    );
                    if let Some(imp) = self.m8.import.as_mut() {
                        imp.odbc = true;
                        imp.elevated = od.elevated;
                    }
                    return;
                }
                Some(Err(e)) => self.error = Some(e),
                None if busy(t("Running query…")) => {}
                None => {
                    self.m8.odbc = Some(od);
                    return;
                }
            }
            od.running = None;
        }
        let mut done = None;
        if od.catalog.is_some() {
            modal(&mut |ui| done = builder_ui(ui, &mut od));
        } else if od.login {
            modal(&mut |ui| done = login_ui(ui, &mut od));
        } else {
            modal(&mut |ui| done = source_ui(ui, &mut od));
        }
        let Some(go) = done else {
            self.m8.odbc = Some(od);
            return;
        };
        if !go {
            return;
        }
        let (dsn, user, password) = (od.dsn.clone(), od.user.clone(), od.password.clone());
        let fail = |(code, m): engine::odbc::Failure| format!("{m} ({code})");
        if od.catalog.is_none() {
            od.loading = Some(Running::start(move || {
                engine::odbc::catalog(&dsn, &user, &password).map_err(fail)
            }));
        } else if let Some(d) = self.doc.as_ref() {
            let (sql, loc) = (od.sql.clone(), d.db.locale.clone());
            od.running = Some(Running::start(move || {
                engine::odbc::query(&dsn, &user, &password, &sql, &loc).map_err(fail)
            }));
        }
        self.m8.odbc = Some(od);
    }

    /// A step's FileMaker path list as a path on this computer (the first
    /// line naming an existing file, relative to the database file's
    /// folder); a URL as it is.
    fn local_source(&self, src: &str) -> String {
        let folder = self
            .doc
            .as_ref()
            .and_then(|d| d.path.as_ref())
            .and_then(|p| p.parent());
        let paths: Vec<_> = script::files::candidates(src)
            .filter(|l| !l.contains("://"))
            .filter_map(|l| script::files::resolve(l, folder))
            .map(|(p, _)| p)
            .collect();
        match paths.iter().find(|p| p.is_file()).or(paths.first()) {
            Some(p) => p.display().to_string(),
            None => src.trim().to_string(),
        }
    }

    /// Specify XML and XSL Options; Continue reads the source, applies the
    /// style sheet and opens the field mapping (FMPXMLRESULT).
    fn xml_ui(&mut self, ctx: &egui::Context) {
        let Some(mut xd) = self.m8.xml.take() else {
            return;
        };
        let mut done = None;
        // VIS-71: a 457 × 363 px WPF dialog; each source a file (chosen
        // with Définir..., shown beside it) or an HTTP request (typed).
        let title = t("Specify XML and XSL Options");
        use crate::wpf;
        let shut = wpf::dialog(ctx, "m8_xml", title, [457.0, 363.0], |ui| {
            use wpf::{INK, at};
            let o = wpf::origin(ui);
            wpf::text(ui, o, 11.0, 41.0, t("Specify XML Data Source"), INK);
            let xsl_on = xd.use_xsl;
            for (y, on, value, http, name, ext) in [
                (
                    66.0,
                    true,
                    &mut xd.xml,
                    &mut xd.xml_http,
                    t("XML data source of the HTTP request"),
                    "xml",
                ),
                (
                    241.0,
                    xsl_on,
                    &mut xd.xsl,
                    &mut xd.xsl_http,
                    t("XSLT source of the HTTP request"),
                    "xsl",
                ),
            ] {
                if wpf::radio(ui, o, 22.0, y + 5.0, t("File"), !*http, on) {
                    *http = false;
                }
                let pick = wpf::button(
                    ui,
                    at(o, [140.0, y, 75.0, 22.0]),
                    t("Specify..."),
                    on && !*http,
                    false,
                );
                #[cfg(not(target_arch = "wasm32"))]
                if pick.clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).pick_file()
                {
                    *value = p.display().to_string();
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (pick, ext);
                if !*http && !value.is_empty() {
                    let r = at(o, [222.0, y + 4.0, 226.0, 15.0]);
                    wpf::text_in(ui, r, value, value, INK);
                }
                let hy = if y < 100.0 { 97.0 } else { 274.0 };
                if wpf::radio(ui, o, 22.0, hy, t("HTTP request:"), *http, on) {
                    *http = true;
                }
                let h = if y < 100.0 { 90.0 } else { 74.0 };
                let mut url = if *http { value.clone() } else { String::new() };
                if wpf::text_box(
                    ui,
                    at(o, [140.0, hy, 308.0, h]),
                    &mut url,
                    name,
                    on && *http,
                )
                .changed()
                {
                    *value = url;
                }
            }
            let r = at(o, [11.0, 216.0, 168.0, 15.0]);
            wpf::check_in(ui, r, t("Use XSL style sheet"), true, &mut xd.use_xsl, true);
            let ok = !xd.xml.trim().is_empty() && (!xd.use_xsl || !xd.xsl.trim().is_empty());
            if wpf::button(
                ui,
                at(o, [293.0, 362.0, 75.0, 22.0]),
                t("Continue..."),
                ok,
                true,
            )
            .clicked()
            {
                done = Some(true);
            }
            if wpf::button(
                ui,
                at(o, [373.0, 362.0, 75.0, 22.0]),
                t("Cancel"),
                true,
                false,
            )
            .clicked()
            {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match done {
            None => self.m8.xml = Some(xd),
            Some(false) => {}
            Some(true) => {
                let read = || -> Result<Vec<u8>, String> {
                    let xml = fetch(xd.xml.trim())?;
                    if !xd.use_xsl {
                        return Ok(xml);
                    }
                    let xsl = fetch(xd.xsl.trim())?;
                    let text = |b: &[u8]| engine::charset::decode(b, Charset::Utf8);
                    Ok(engine::import::xslt(&text(&xml), &text(&xsl))?.into_bytes())
                };
                match read().and_then(|b| Ok((engine::import::read_rows(Format::Xml, &b)?, b))) {
                    Ok((rows, bytes)) => {
                        let name = xd.xml.trim().to_string();
                        self.open_mapping(
                            name,
                            Format::Xml,
                            Vec::new(),
                            rows,
                            true,
                            bytes,
                            BTreeMap::new(),
                        );
                        if let Some(imp) = self.m8.import.as_mut() {
                            imp.elevated = xd.elevated;
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    /// Importable fields of occurrence `o`'s table (normal fields), in
    /// creation order.
    fn importable(&self, o: Option<Occ>) -> Vec<(u32, String)> {
        let (Some(d), Some(t)) = (self.doc.as_ref(), o.and_then(|o| self.table_in(o))) else {
            return Vec::new();
        };
        d.db.table(t).map_or(Vec::new(), |x| {
            x.fields
                .iter()
                .filter(|f| f.kind == FieldKind::Normal)
                .map(|f| (f.id, f.name.clone()))
                .collect()
        })
    }

    /// The fields the mapping dialog maps to: the target table's, or the
    /// new table's by column number.
    fn target_fields(&self, imp: &Import) -> Vec<(u32, String)> {
        match imp.new_table {
            true => (0..).zip(imp.new_names.iter().cloned()).collect(),
            false => self.importable(imp.to),
        }
    }

    /// The target-table menu's occurrences other than `o`: those related
    /// to it, then the others; `false`: a table BaseCraft cannot import
    /// into, shown greyed.
    fn import_targets(&self, o: Option<Occ>) -> [Vec<(Occ, String, bool)>; 2] {
        let Some(d) = self.doc.as_ref() else {
            return Default::default();
        };
        // The server takes the records of the tables its layouts show.
        let hosted = self.hosted();
        let sent = |t: u32| {
            let on = |l: &fmp12::layouts::Layout| {
                let to = (l.table_occurrence & 0xFFF) as u32;
                d.db.table_of(to).is_some_and(|x| x.id == t)
            };
            !hosted || d.layouts.iter().any(on)
        };
        let mut all: Vec<_> = (d.db.occurrences.iter())
            .filter(|x| Some(Occ(x.id)) != o)
            .map(|x| {
                let written = d.db.write_error(x.id).is_none();
                (Occ(x.id), x.name.clone(), written && sent(x.base_table))
            })
            .collect();
        all.sort_by_key(|x| x.1.to_lowercase());
        let related = |x: Occ| o.is_some_and(|o| d.db.is_related(o.0, x.0));
        let (rel, unrel) = all.into_iter().partition(|x| related(x.0));
        [rel, unrel]
    }

    /// Back from Manage Database over the dialog: the mapping keeps what
    /// still exists; an arrangement not made by hand gives the columns
    /// without a field one that was added.
    fn after_manage_database(&self, imp: &mut Import) {
        if imp.new_table {
            return;
        }
        if !imp.to.is_some_and(|o| self.table_in(o).is_some()) {
            imp.to = self.occ();
            let order = imp.default_order();
            return self.arrange(imp, order);
        }
        let fields = self.target_fields(imp);
        for t in &mut imp.targets {
            *t = t.filter(|t| fields.iter().any(|f| f.0 == *t));
        }
        let (kept, arrows) = (imp.targets.clone(), imp.arrows.clone());
        self.arrange(imp, imp.order);
        for (i, was) in kept.iter().enumerate() {
            if was.is_some() {
                (imp.targets[i], imp.arrows[i]) = (*was, arrows[i]);
            } else if kept.contains(&imp.targets[i]) {
                (imp.targets[i], imp.arrows[i]) = (None, Arrow::Skip);
            }
        }
    }

    /// Gives each source column its target field, in `order`.
    fn arrange(&self, imp: &mut Import, order: Arrange) {
        imp.order = order;
        let n = imp.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if imp.new_table {
            let names = imp.first == FirstRecord::Names;
            let header = imp.rows.first().filter(|_| names);
            imp.new_names = crate::launch::column_names(header.map_or(&[], |r| r), n);
        }
        let mut fields = self.target_fields(imp);
        // A new table has a field per column, whatever the order asked.
        if !imp.new_table {
            if order == Arrange::Custom {
                imp.targets.resize(n, None);
                imp.arrows.resize(n, Arrow::Skip);
                return;
            }
            let last = imp.to.and_then(|o| self.m8.last_import.get(&o));
            if let Some(last) = last.filter(|_| order == Arrange::Last) {
                let there = |t: u32| fields.iter().any(|f| f.0 == t);
                (imp.targets, imp.arrows) = (0..n)
                    .map(|i| match last.get(i) {
                        Some(&(Some(t), a)) if there(t) => (Some(t), a),
                        _ => (None, Arrow::Skip),
                    })
                    .unzip();
                return;
            }
            let d = self.doc.as_ref();
            let table = d.zip(imp.to).and_then(|(d, o)| d.db.table_of(o.0));
            match order {
                Arrange::Name => fields.sort_by_key(|f| f.1.to_lowercase()),
                Arrange::Type => fields.sort_by_key(|f| {
                    use fmp12::schema::DataType::*;
                    let ty = table.and_then(|t| t.field(f.0)).map(|f| f.data_type);
                    [Text, Number, Date, Time, Timestamp, Container]
                        .iter()
                        .position(|t| Some(*t) == ty)
                }),
                _ => {}
            }
        }
        let by_name = order == Arrange::Matching && !imp.new_table;
        let names = imp.rows.first().cloned().unwrap_or_default();
        imp.targets = (0..n)
            .map(|i| {
                if !by_name {
                    return fields.get(i).map(|f| f.0);
                }
                let n = names.get(i).map_or("", |s| s.trim());
                fields
                    .iter()
                    .find(|f| f.1.eq_ignore_ascii_case(n))
                    .map(|f| f.0)
            })
            .collect();
        imp.arrows = imp
            .targets
            .iter()
            .map(|x| {
                if x.is_some() {
                    Arrow::Import
                } else {
                    Arrow::Skip
                }
            })
            .collect();
    }

    fn run_import(&mut self, imp: &Import) {
        let fields = self.target_fields(imp);
        let name = |f: Option<u32>| {
            f.and_then(|f| fields.iter().find(|x| x.0 == f))
                .map_or(String::new(), |x| x.1.clone())
        };
        let names: Vec<String> = imp
            .targets
            .iter()
            .zip(&imp.arrows)
            .map(|(f, a)| match a {
                Arrow::Skip => String::new(),
                _ => name(*f),
            })
            .collect();
        // 🔸 A column not imported gets no field in a new table.
        let made: Vec<_> = (0..)
            .zip(&names)
            .filter(|(_, n)| !n.is_empty())
            .map(|(i, n)| imp.new_field(i, n))
            .collect();
        let match_fields: Vec<String> = imp
            .targets
            .iter()
            .zip(&imp.arrows)
            .filter(|(f, a)| **a == Arrow::Match && f.is_some())
            .map(|(f, _)| name(*f))
            .collect();
        let mode = match imp.action {
            Action::Add => engine::import::Mode::Add,
            Action::Replace => engine::import::Mode::Replace {
                add_remaining: imp.add_remaining,
            },
            Action::Update => engine::import::Mode::Update {
                match_fields,
                add_remaining: imp.add_remaining,
            },
        };
        let source = imp.tables.get(imp.src_table);
        // Files kept outside the source: not imported, so they are named.
        let unread: Vec<&str> = (source.iter())
            .flat_map(|t| t.rows.first().into_iter().flatten().zip(&names))
            .filter(|(n, to)| !to.is_empty() && source.is_some_and(|t| t.unread.contains(*n)))
            .map(|(n, _)| n.as_str())
            .collect();
        let unread = unread.join(", ");
        let opts = engine::import::Options {
            format: imp.format,
            // Its names are not used: the mapping is by order.
            first_row_names: imp.first != FirstRecord::Data,
            mapping: engine::import::Mapping::ByOrder(names),
            mode,
            // Ticked: every target field that has an auto-enter option.
            auto_enter: imp.auto_enter,
            auto_off: imp.auto_off.clone(),
            charset: imp.charset,
            delimiter: imp.delimiter,
            split_repetitions: imp.split,
            pictures: imp.pictures.clone(),
            containers: source.map_or_else(Default::default, |t| t.containers.clone()),
            text_cells: imp.text_cells.clone(),
            stylesheet: None,
            // The rows are read already.
            sheet: None,
            odbc: imp.odbc,
        };
        let result = if !imp.new_table {
            let Some((o, tb)) = imp.to.and_then(|o| Some((o, self.table_in(o)?))) else {
                return;
            };
            // What is being edited goes to the same file; its commit's
            // script may move the records found.
            if fmp12::graph::external_source(tb).is_some() {
                let (ok, again) = (self.commit_record(), imp.clone());
                if !self.or_later(ok, move |a| a.run_import(&again)) {
                    return;
                }
            }
            let found = self.found(o).clone();
            let import = |db: &mut engine::Database| {
                // Not for a new table, which needs the account's own full
                // access.
                db.access.elevated = imp.elevated;
                let rep = engine::import::import(db, tb, &found, imp.rows.clone(), &opts);
                db.access.elevated = false;
                rep
            };
            let foreign = fmp12::graph::external_source(tb).is_some();
            let rep = if foreign {
                let touched = match imp.action {
                    Action::Add => &[][..],
                    _ => &found,
                };
                let mut rep = Err(String::new());
                if !self.bulk_foreign(tb, touched, false, |db| rep = import(db)) {
                    return;
                }
                rep
            } else {
                let Some(d) = self.doc.as_mut() else { return };
                let ids = |d: &engine::Database| -> Vec<u32> {
                    let t = d.table(tb).map(|t| t.records.iter().map(|r| r.id));
                    t.into_iter().flatten().collect()
                };
                let was = ids(&d.db);
                let rep = import(&mut d.db);
                // The table's other found sets, as for a record made.
                let m = script::Moved::new(&was, &ids(&d.db));
                self.back_windows_moved(tb, &m);
                self.found_moved(tb, &m);
                rep
            };
            rep.map(|rep| Some((Some(o), rep)))
        } else if made.is_empty() {
            Err(t("There is no column to import: the table is not created.").to_string())
        } else {
            self.import_new_table(imp.table_name(), made, |db, tb| {
                engine::import::import(db, tb, &[], imp.rows.clone(), &opts)
            })
            // A new table's records are all found.
            .map(|made| made.map(|(_, rep)| (None, rep)))
        };
        match result {
            Ok(None) => {}
            Ok(Some((o, rep))) => {
                let n = rep.added.len() + rep.updated.len();
                match o.and_then(|o| self.table_in(o)) {
                    Some(tb) => self.changed(tb),
                    None => self.dirty = true,
                }
                // IO-04 §2.2, 🔸 for a target that is not the layout's.
                if let Some(o) = o {
                    let map = imp.targets.iter().copied().zip(imp.arrows.iter().copied());
                    self.m8.last_import.insert(o, map.collect());
                    self.found.insert(o, rep.found.clone());
                    self.sorted.remove(&o);
                    self.current.insert(o, 0);
                }
                let mut summary = format!(
                    "{} {n}\n{} {}",
                    t("Total records added / updated:"),
                    t("Total records skipped due to errors:"),
                    rep.skipped
                );
                if !unread.is_empty() {
                    summary += &format!("\n{} {unread}", t(UNREAD_FILES));
                }
                self.messages
                    .push((t("Import Summary").to_string(), summary));
                if imp.skipped_files > 0 {
                    let (n, folder) = (imp.skipped_files, &imp.name);
                    let msg = if i18n::french() {
                        fmstore::folderimport::skipped_alert(n, folder)
                    } else {
                        format!(
                            "{n} file(s) in “{folder}” could not be imported because they are not of the specified type."
                        )
                    };
                    self.messages.push((t("Import Records").to_string(), msg));
                }
            }
            // The refused action's own alert says it.
            Err(e) if e == engine::DENIED_MESSAGE => {}
            Err(e) => {
                let e = match e.as_str() {
                    engine::import::TOO_MANY_REPETITIONS => {
                        t(engine::import::TOO_MANY_REPETITIONS).to_string()
                    }
                    _ => e,
                };
                self.messages.push((t("Import Records").to_string(), e));
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn write_export(&mut self, ctx: &egui::Context, ex: Export) {
        self.export_to(ctx, ex, Default::default());
    }

    /// The save dialog offers every type; the file's extension picks it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn write_export(&mut self, ctx: &egui::Context, mut ex: Export) {
        let name = self.doc.as_ref().map_or(String::new(), |d| d.name.clone());
        let mut dlg = rfd::FileDialog::new().set_file_name(format!("{name}.csv"));
        for f in EXPORT_FORMATS {
            dlg = dlg.add_filter(format_name(f), &[extension(f)]);
        }
        let Some(p) = crate::launch::save_file(dlg) else {
            return;
        };
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
        if let Some(f) = EXPORT_FORMATS
            .into_iter()
            .find(|f| ext.as_deref() == Some(extension(*f)))
        {
            ex.format = f;
        }
        if crate::windows::is_open(&self.open_paths(), &p) {
            self.error = Some(crate::windows::open_already(&p));
            return;
        }
        self.export_to(ctx, ex, p);
    }

    /// Writes the export to `path`, an Excel file once its options are
    /// given.
    fn export_to(&mut self, ctx: &egui::Context, ex: Export, path: std::path::PathBuf) {
        if ex.format == Format::Xlsx {
            return self.ask_excel(Some(ex), path);
        }
        let file = self.export_bytes(&ex);
        self.write_output_file(ctx, file, &path);
    }

    pub(crate) fn ask_excel(&mut self, export: Option<Export>, path: std::path::PathBuf) {
        self.m8.excel = Some(ExcelDialog {
            export,
            path,
            options: Default::default(),
            current: false,
            calc: None,
        });
    }

    /// Writes `file` (its default name and contents) to `path`; in the
    /// browser it is downloaded.
    fn write_output_file(
        &mut self,
        ctx: &egui::Context,
        file: Option<(String, Vec<u8>)>,
        path: &std::path::Path,
    ) {
        let Some((name, bytes)) = file else { return };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (ctx, name);
            if let Err(e) = fmstore::session::write_atomic(path, &bytes) {
                self.error = Some(e.to_string());
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            let ext = name.rsplit('.').next().unwrap_or_default().to_string();
            save_bytes(ctx, name, &ext, bytes, &mut self.error);
        }
    }

    /// *Options Excel* (IO-02 §2.1; §2.5 with *Enregistrer :*). A text is
    /// typed, or calculated for the current record with *Définir…*.
    /// ponytail: no VIS sheet, the rectangles are BaseCraft's.
    fn excel_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, at};
        let Some(mut x) = self.m8.excel.take() else {
            return;
        };
        let record = self.current_record();
        let (to, table) = (self.occ().map_or(0, |o| o.0), self.table().unwrap_or(0));
        let db = self.doc.as_ref().map(|d| &d.db);
        let layout = x.export.is_none();
        let title = match layout {
            true => t("\"Save Records as Excel\" Options"),
            false => t("Excel Options"),
        };
        let top = if layout { 90.0 } else { 42.0 };
        let mut done = None;
        let size = [480.0, top + 146.0];
        let shut = wpf::dialog(ctx, "m8_excel", title, size, |ui| {
            let o = wpf::origin(ui);
            if layout {
                wpf::text(ui, o, 17.0, 42.0, t("Save:"), INK);
                for (y, current, s) in [
                    (42.0, false, t("Records being browsed")),
                    (62.0, true, t("Current record")),
                ] {
                    if wpf::radio(ui, o, 130.0, y, s, x.current == current, true) {
                        x.current = current;
                    }
                }
            }
            let names = &mut x.options.names_row;
            wpf::check(ui, o, 17.0, top, t(EXCEL_NAMES), names, true);
            let labels = ["Worksheet:", "Title:", "Subject:", "Author:"];
            for (i, label) in labels.into_iter().enumerate() {
                let y = top + 24.0 + 28.0 * i as f32;
                wpf::text_right(ui, o, 124.0, y + 4.0, t(label));
                let v = match i {
                    0 => &mut x.options.sheet,
                    1 => &mut x.options.title,
                    2 => &mut x.options.subject,
                    _ => &mut x.options.author,
                };
                wpf::text_box(ui, at(o, [130.0, y, 240.0, 22.0]), v, t(label), true);
                let r = at(o, [380.0, y, 85.0, 22.0]);
                ui.push_id(i, |ui| {
                    if wpf::button(ui, r, t("Specify..."), true, false).clicked() {
                        // What is typed, as a text of the calculation.
                        let v = v.replace('\\', "\\\\").replace('"', "\\\"");
                        let c = if v.is_empty() { v } else { format!("\"{v}\"") };
                        x.calc = Some((i, c, to, String::new()));
                    }
                });
            }
            let y = top + 143.0;
            if wpf::button(ui, at(o, [302.0, y, 78.0, 22.0]), "OK", true, true).clicked() {
                done = Some(true);
            }
            let r = at(o, [387.0, y, 78.0, 22.0]);
            if wpf::button(ui, r, t("Cancel"), true, false).clicked() {
                done = Some(false);
            }
        });
        // The calculation, over this dialog.
        if let (Some((i, calc, occ, search)), Some(db)) = (x.calc.as_mut(), db) {
            let mut ok = false;
            let title = crate::tr("Specify Calculation");
            let shut = wpf::dialog(ctx, "m8_excel_calc", title, [660.0, 420.0], |ui| {
                egui::Frame::NONE.inner_margin(10).show(ui, |ui| {
                    crate::workspace::calc_editor(ui, db, occ, search, calc);
                    ok = ui.button("OK").clicked();
                });
            });
            if ok {
                let v = match calc.trim() {
                    "" => String::new(),
                    c => engine::stored_text(&db.eval_source(c, table, to, record), &db.locale),
                };
                match i {
                    0 => x.options.sheet = v,
                    1 => x.options.title = v,
                    2 => x.options.subject = v,
                    _ => x.options.author = v,
                }
            }
            if ok || shut {
                x.calc = None;
            }
            done = None;
        } else if shut {
            done = Some(false);
        }
        match done {
            None => self.m8.excel = Some(x),
            Some(false) => {}
            Some(true) => {
                let file = match x.export {
                    Some(mut ex) => {
                        ex.excel = x.options;
                        self.export_bytes(&ex)
                    }
                    None => self.excel_bytes(x.current, x.options).map(|b| {
                        let name = self.doc.as_ref().map_or("", |d| d.name.as_str());
                        (format!("{name}.xlsx"), b)
                    }),
                };
                self.write_output_file(ctx, file, &x.path);
            }
        }
    }

    /// The exported file: its default name and contents.
    fn export_bytes(&mut self, ex: &Export) -> Option<(String, Vec<u8>)> {
        self.elevated(ex.elevated, |app| app.export_file(ex))
    }

    /// The sort fields ticked under « Group by ».
    fn ticked(&self, ex: &Export) -> Vec<u32> {
        let ticked = self.current_sort().iter().zip(&ex.group);
        ticked.filter(|x| *x.1).map(|x| x.0.0).collect()
    }

    fn export_file(&mut self, ex: &Export) -> Option<(String, Vec<u8>)> {
        let o = self.occ()?;
        let found = self.found(o).clone();
        let sort: Vec<u32> = self.current_sort().iter().map(|k| k.0).collect();
        let d = self.doc.as_ref()?;
        let columns: Vec<engine::export::Column> = ex
            .fields
            .iter()
            .filter_map(|&(to, f, by)| {
                let tbl = d.db.table_of(to)?;
                let fd = tbl.field(f)?;
                let name = if to == ex.to {
                    fd.name.clone()
                } else {
                    let o = d.db.occurrences.iter().find(|o| o.id == to)?;
                    format!("{}::{}", o.name, fd.name)
                };
                Some(engine::export::Column {
                    to,
                    table: tbl.id,
                    field: f,
                    name: engine::export::name_by(tbl, name, by),
                    data_type: fd.data_type,
                    by,
                })
            })
            .collect();
        let group = self.ticked(ex);
        let file_name = format!("{}.fmp12", d.name);
        let out = engine::export::Export {
            db: &d.db,
            to: ex.to,
            found: &found,
            columns: &columns,
            formatted: ex.formatted,
            file_name: &file_name,
            group_by: &group,
            sort: &sort,
            charset: ex.charset,
            layout: Some(ex.layout),
        };
        let bytes = match ex.format {
            Format::Xlsx => Ok(out.xlsx(&ex.excel)),
            f => out.write(f),
        };
        let lost = match (&bytes, ex.format) {
            (Ok(b), f @ (Format::Tab | Format::Csv | Format::Merge)) => {
                let charset = Charset::Utf8;
                let whole = engine::export::Export { charset, ..out }.write(f);
                whole.is_ok_and(|w| w != engine::charset::decode(b, ex.charset).into_bytes())
            }
            _ => false,
        };
        if lost {
            let set = ex.charset.label();
            let msg = if i18n::french() {
                format!(
                    "Certains caractères n'existent pas dans le jeu {set} et sont remplacés par « ? » dans le fichier exporté. Pour les garder, exportez en Unicode (UTF-8)."
                )
            } else {
                format!(
                    "Some characters do not exist in {set} and are replaced by “?” in the exported file. To keep them, export in Unicode (UTF-8)."
                )
            };
            self.messages.push((self::t("Export Records…").into(), msg));
        }
        match bytes {
            Ok(b) => Some((format!("{}.{}", d.name, extension(ex.format)), b)),
            Err(e) => {
                self.messages
                    .push((self::t("Export Records…").to_string(), e));
                None
            }
        }
    }

    /// Draws the open dialogs and handles their shortcuts. Called once per frame.
    pub fn records_dialogs(&mut self, ctx: &egui::Context) {
        let picked = self.m8.picked.borrow_mut().take();
        if let Some((name, bytes)) = picked {
            self.start_import(name, bytes);
        }
        self.confirm_ui(ctx);
        self.omit_ui(ctx);
        self.find_replace_ui(ctx);
        self.replace_contents_ui(ctx);
        self.import_ui(ctx);
        self.folder_ui(ctx);
        self.xml_ui(ctx);
        self.odbc_ui(ctx);
        self.export_ui(ctx);
        self.excel_ui(ctx);
    }

    /// The portal row worked in: (table, record index).
    pub(crate) fn portal_row(&self) -> Option<(u32, usize)> {
        let (_, t, id, _) = self.m8.portal_row?;
        let d = self.doc.as_ref()?;
        let r = d.db.table(t)?.records.iter().position(|r| r.id == id)?;
        Some((t, r))
    }

    /// The active portal row as calculations see it
    /// ([`engine::Windows::portal_row`]).
    pub(crate) fn seen_row(&self) -> Option<(u32, usize)> {
        let (to, _, id, _) = self.m8.portal_row?;
        match id {
            0 => Some((to, engine::CREATION_ROW)),
            _ => Some((to, self.portal_row()?.1)),
        }
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(c) = self.m8.confirm else { return };
        let n = self.occ().map_or(0, |o| self.found(o).len());
        // Delete Record with a portal row active deletes that row's record.
        let row = self
            .portal_row()
            .filter(|_| matches!(c, Confirm::Delete) && !self.portal_row_locked());
        let (msg, ok) = match c {
            Confirm::Delete if row.is_some() => (
                t("Permanently delete this related record?").to_string(),
                t("Delete"),
            ),
            Confirm::Delete => (
                t("Permanently delete this ENTIRE record?").to_string(),
                t("Delete"),
            ),
            Confirm::DeleteAll => (
                if i18n::french() {
                    format!(
                        "Supprimer définitivement les {n} enregistrement(s) de l'ensemble trouvé ?"
                    )
                } else {
                    format!("Permanently delete ALL {n} record(s) in this found set?")
                },
                t("Delete All"),
            ),
            Confirm::Relookup => {
                let field = self.focused_field_ref().and_then(|(to, f)| {
                    let db = &self.doc.as_ref()?.db;
                    Some(db.table_of(to)?.field(f)?.name.as_str())
                });
                (relookup_text(field.unwrap_or_default(), n), "OK")
            }
        };
        let Some(yes) = confirm_alert(ctx, "m8_confirm", &msg, ok) else {
            return;
        };
        self.m8.confirm = None;
        if !yes {
            return;
        }
        if c == Confirm::Relookup {
            self.relookup();
            return;
        }
        let foreign = |t: u32| fmp12::graph::external_source(t).is_some();
        if let Some((pt, r)) = row {
            if self.open_elsewhere(pt, r) {
                return;
            }
            match foreign(pt) {
                true => self.delete_foreign_row(pt, r),
                false => self.delete_row(pt, r),
            }
            self.m8.portal_row = None;
            return;
        }
        let Some(tb) = self.table() else { return };
        // One open in another window stays.
        let going = match c {
            Confirm::DeleteAll => self.occ().map_or(Vec::new(), |o| self.found(o).clone()),
            _ => self.current_record().into_iter().collect(),
        };
        if self.any_elsewhere(tb, &going) {
            return;
        }
        match c {
            Confirm::Delete => {
                if let Some(r) = self.current_record() {
                    match foreign(tb) {
                        true => self.delete_foreign(tb, r),
                        false => self.delete_records(&[r]),
                    }
                }
            }
            Confirm::DeleteAll if foreign(tb) => self.delete_found_foreign(),
            Confirm::DeleteAll => {
                let Some(o) = self.occ() else { return };
                let all = self.found(o).clone();
                self.delete_records(&all);
            }
            Confirm::Relookup => {}
        }
        self.fire(fmp12::triggers::event::RECORD_LOAD);
    }

    /// « Ignorer enregistrements suivants » at VIS-50's rectangles: a
    /// 253 × 87 px WPF dialog.
    fn omit_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, at};
        let Some((mut s, mut selected)) = self.m8.omit.take() else {
            return;
        };
        let mut done = None;
        let title = t("Omit Multiple Records");
        let shut = wpf::dialog(ctx, "m8_omit", title, [253.0, 87.0], |ui| {
            let o = wpf::origin(ui);
            wpf::text(
                ui,
                o,
                8.0,
                39.0,
                t("Starting with the current record,"),
                INK,
            );
            let label = t("omit");
            wpf::text(ui, o, 8.0, 61.0, label, INK);
            if !selected {
                wpf::select_all(ui, label);
                selected = true;
            }
            // FND-05 v1.1 §2.6: digits only; a minus or a letter typed is
            // refused, the text and its selection left as they were.
            let id = ui.scope_id().with(("wpf_box", label));
            if ui.memory(|m| m.has_focus(id)) {
                ui.input_mut(|i| {
                    i.events.retain(|e| match e {
                        egui::Event::Text(x) | egui::Event::Paste(x) => {
                            x.chars().all(|c| c.is_ascii_digit())
                        }
                        _ => true,
                    })
                });
            }
            let r = wpf::text_box(ui, at(o, [50.0, 58.0, 73.0, 22.0]), &mut s, label, true);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = Some(true);
            }
            wpf::text(ui, o, 128.0, 61.0, t("record(s)."), INK);
            if wpf::button(ui, at(o, [119.0, 92.0, 60.0, 22.0]), t("Omit"), true, true).clicked() {
                done = Some(true);
            }
            if wpf::button(
                ui,
                at(o, [185.0, 92.0, 58.0, 22.0]),
                t("Cancel"),
                true,
                false,
            )
            .clicked()
            {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match done {
            None => self.m8.omit = Some((s, selected)),
            Some(true) => {
                // Digits only: too many of them is more than any count.
                let n = match s.trim() {
                    "" => 0,
                    s => s.parse().unwrap_or(usize::MAX),
                };
                match self.omit_multiple(n) {
                    // The dialog stays, on the largest number accepted.
                    Err(max) if max > 0 => self.m8.omit = Some((max.to_string(), false)),
                    _ => {}
                }
            }
            Some(false) => {}
        }
    }

    /// « Rechercher et remplacer » at VIS-18's rectangles: a 613 × 169 px
    /// WPF dialog, the five buttons 141 px wide on the right.
    fn find_replace_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, at};
        let Some(mut st) = self.m8.find.take() else {
            return;
        };
        if !st.shown {
            self.m8.find = Some(st);
            return;
        }
        let mut act = None;
        // APP-15 §2.5: Layout mode greys « Search across » and « Search
        // within ».
        let groups = self.mode() != Mode::Layout;
        let shut = wpf::modeless_dialog(ctx, "m8_find", t("Find/Replace"), [613.0, 169.0], |ui| {
            let o = wpf::origin(ui);
            let find = t("Find what:");
            wpf::text(ui, o, 11.0, 47.0, find, INK);
            if !st.focused {
                wpf::select_all(ui, find);
                st.focused = true;
            }
            let what = wpf::text_box(
                ui,
                at(o, [101.0, 43.0, 306.0, 22.0]),
                &mut st.q.find,
                find,
                true,
            );
            let with = t("Replace with:");
            wpf::text(ui, o, 11.0, 76.0, with, INK);
            let by = wpf::text_box(
                ui,
                at(o, [101.0, 72.0, 306.0, 22.0]),
                &mut st.q.replace,
                with,
                true,
            );
            // Enter in either box is Find Next. (The default button does
            // it only in an OS window of its own: this dialog, not modal,
            // may be drawn in the layout's.)
            if (what.lost_focus() || by.lost_focus())
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                act = Some(0);
            }
            wpf::text(ui, o, 11.0, 104.0, t("Direction:"), INK);
            let name = |d| match d {
                Direction::Forward => t("Forward"),
                Direction::Backward => t("Backward"),
                Direction::All => t("All"),
            };
            let items = [Direction::Forward, Direction::Backward, Direction::All]
                .map(|d| (d, name(d), d == st.dir));
            let r = at(o, [101.0, 101.0, 99.0, 21.0]);
            if let Some(d) = wpf::combo(ui, r, "fr_dir", name(st.dir), true, &items) {
                st.dir = d;
            }
            // No room for a status line: the last result sits left of the
            // option groups, cut to its place (named in full).
            if !st.status.is_empty() {
                let r = at(o, [11.0, 126.0, 128.0, 15.0]);
                wpf::text_in(ui, r, &st.status, &st.status, INK);
            }
            wpf::text(ui, o, 146.0, 126.0, t("Search across:"), INK);
            wpf::text(ui, o, 317.0, 126.0, t("Search within:"), INK);
            wpf::check(
                ui,
                o,
                11.0,
                151.0,
                t("Match case"),
                &mut st.q.match_case,
                true,
            );
            wpf::check(
                ui,
                o,
                11.0,
                173.0,
                t("Match whole word"),
                &mut st.q.whole_word,
                true,
            );
            // WPF stretches the first group's buttons to its column, 158 px.
            for (y, v, s) in [
                (152.0, false, "All records"),
                (174.0, true, "Current record"),
            ] {
                if wpf::radio_in(
                    ui,
                    at(o, [143.0, y, 158.0, 14.0]),
                    t(s),
                    st.current_only == v,
                    groups,
                ) {
                    st.current_only = v;
                }
            }
            for (y, v, s) in [(152.0, false, "All fields"), (174.0, true, "Current field")] {
                if wpf::radio(ui, o, 316.0, y, t(s), st.current_field == v, groups) {
                    st.current_field = v;
                }
            }
            for (y, label, a) in [
                (41.0, "Find Next", 0),
                (68.0, "Replace & Find", 1),
                (95.0, "Replace", 2),
                (122.0, "Replace All", 3),
                (168.0, "Close", 9),
            ] {
                if wpf::button(ui, at(o, [463.0, y, 141.0, 22.0]), t(label), true, a == 0).clicked()
                {
                    act = Some(a);
                }
            }
        });
        st.shown = !shut && act != Some(9);
        match act {
            Some(3) => st.confirm_all = true,
            Some(a) if a != 9 => self.find_replace_do(ctx, &mut st, a),
            _ => {}
        }
        // APP-12 v1.1 §2.5: Replace All asks first, OK / Cancel.
        // ponytail: the alert's size was not measured; VIS-55's, taller.
        if st.confirm_all {
            let msg = replace_all_question(&st);
            let done = wpf::alert(
                ctx,
                "m8_replace_all",
                [367.0, 190.0],
                (&msg, [61.0, 41.0]),
                None,
                &[
                    ("OK", [218.0, 157.0, 70.0, 22.0]),
                    (t("Cancel"), [296.0, 157.0, 60.0, 22.0]),
                ],
            );
            if let Some(i) = done {
                st.confirm_all = false;
                if i == 0 {
                    self.find_replace_do(ctx, &mut st, 3);
                }
            }
        }
        self.m8.find = Some(st);
    }

    /// Find Next (0), Replace & Find (1), Replace (2), Replace All (3);
    /// from the selection of the field being edited, else from the last
    /// match while it is still the one on screen.
    fn find_replace_do(&mut self, ctx: &egui::Context, st: &mut FindDialog, act: u8) {
        st.status.clear();
        // APP-12 §2.4: Layout mode searches the text objects.
        // ponytail: nothing is replaced in them (not observed); the
        // Replace buttons only search there.
        if self.mode() == Mode::Layout {
            if act <= 1
                && let Some(ds) = self.designer.as_mut()
            {
                st.searched = true;
                // APP-12 v1.1 §2.5: no match shows nothing.
                ds.find_text(&st.q);
            }
            return;
        }
        // APP-15 §2.5: Find mode opens the dialog; what it searches there
        // was not observed, so nothing is searched.
        if self.mode() == Mode::Find {
            return;
        }
        let (Some(o), Some(t0)) = (self.occ(), self.table()) else {
            return;
        };
        let mut fields = self.layout_fields();
        if st.current_field {
            // APP-D2 R7: without an active field nothing is searched.
            if self.focused_field().is_none() {
                self.messages
                    .push((String::new(), no_active_field().into()));
                return;
            }
            // ponytail: a related field is not searched.
            let own = self.focused_own_field();
            fields.retain(|f| Some(*f) == own);
        }
        let pos = self.current.get(&o).copied().unwrap_or(0);
        let found = self.found(o).clone();
        let records: Vec<usize> = if st.current_only {
            found.get(pos).copied().into_iter().collect()
        } else {
            found.clone()
        };
        // The last match counts only while its record is the current one, its
        // field on the layout and no other field was entered since: a sort, a
        // find or a move leaves it behind.
        let record_id = |app: &Self, r: Option<&usize>| {
            let t = app.doc.as_ref()?.db.table(t0)?;
            Some(t.records.get(*r?)?.id)
        };
        let here = record_id(self, found.get(pos));
        let (entered, own) = (self.m8.focus, self.focused_own_field());
        let at = st.last_at.take().filter(|a| (a.0, Some(a.1)) == (o, here));
        st.last = st.last.take().and_then(|h| {
            let same = at?.2 == entered || own == Some(h.field);
            (same && fields.contains(&h.field)).then_some(Hit {
                pos: if st.current_only { 0 } else { pos },
                ..h
            })
        });
        st.last_at = at;
        let sel = self.selection_hit(t0, &records);
        // Replace: the selection, or the last match, if it still matches;
        // a field that cannot be modified gives an alert (APP-12 §2.3).
        let target = sel.clone().or_else(|| st.last.clone());
        if matches!(act, 1 | 2)
            && let Some(h) = &target
            && let Some(&r) = records.get(h.pos)
            && self.doc.as_ref().is_some_and(|d| {
                let text = engine::replace::text_of(&d.db, t0, r, h.field, true);
                st.q.matches(&text).contains(&h.range)
            })
            && !self.modifiable(t0, r, h.field)
        {
            self.messages.push((
                String::new(),
                i18n::tr(
                    "This operation could not be completed because the target field is not modifiable.",
                )
                .to_string(),
            ));
            return;
        }
        if matches!(act, 1 | 2)
            && let Some(&r) = target.as_ref().and_then(|h| records.get(h.pos))
            && self.open_elsewhere(t0, r)
        {
            return;
        }
        // APP-D2 R14: Replace All leaves the records another window has open.
        let held = match act {
            3 => self.held_elsewhere(t0, &records),
            _ => Vec::new(),
        };
        let Some(d) = self.doc.as_mut() else { return };
        let db = &mut d.db;
        if act == 3 {
            let free: Vec<usize> = (records.iter().copied())
                .filter(|r| !held.contains(r))
                .collect();
            let hits = engine::replace::hits(db, t0, &held, &fields, &st.q);
            let locked: std::collections::BTreeSet<usize> = hits.iter().map(|h| h.pos).collect();
            let fixed = engine::replace::prohibited_hits(db, t0, &free, &fields, &st.q);
            let n = engine::replace::replace_all(db, t0, &free, &fields, &st.q);
            if !locked.is_empty() || fixed > 0 {
                let msg = replace_all_skipped(locked.len(), fixed);
                self.messages.push((String::new(), msg));
            }
            self.dirty |= n > 0;
            st.status = if i18n::french() {
                format!("{n} occurrence(s) remplacée(s).")
            } else {
                format!("{n} occurrence(s) replaced.")
            };
            st.last = None;
            return;
        }
        // ponytail: field values carry no style runs yet (APP-11), so the
        // replacement keeps the replaced text's style trivially; with styled
        // values it must take the run of the replaced characters.
        let mut start = sel.or_else(|| st.last.clone());
        if matches!(act, 1 | 2)
            && let Some(h) = &target
            && engine::replace::replace_hit(db, t0, &records, &st.q, h)
        {
            self.dirty = true;
            // The next search starts after the replacement.
            let end = h.range.start + st.q.replace.len();
            let done = Hit {
                range: h.range.start..end,
                ..h.clone()
            };
            st.last = Some(done.clone());
            st.last_at = here.map(|id| (o, id, entered));
            if act == 2 {
                if let Some(&r) = records.get(done.pos) {
                    self.select_match(ctx, t0, r, &done);
                }
                return;
            }
            start = Some(done);
        }
        // APP-12 §2.3: « Vers l'avant » goes on from the first record after
        // the last one.
        let dir = match st.dir {
            Direction::Forward => Direction::All,
            d => d,
        };
        // Without a previous hit, a search starts at the current record:
        // forward just after the record before it, backward at its end.
        let start = start.or_else(|| {
            let back = usize::from(st.dir != Direction::Backward);
            let before = pos.checked_sub(back).filter(|_| !st.current_only)?;
            Some(Hit {
                pos: before,
                field: u32::MAX,
                range: usize::MAX..usize::MAX,
            })
        });
        let next =
            engine::replace::find_next_any(db, t0, &records, &fields, &st.q, start.as_ref(), dir);
        st.searched = true;
        match next {
            Some(h) => {
                if !st.current_only {
                    self.current.insert(o, h.pos);
                }
                if let Some(&r) = records.get(h.pos) {
                    self.select_match(ctx, t0, r, &h);
                }
                let Some(db) = self.doc.as_ref().map(|d| &d.db) else {
                    return;
                };
                let name = db
                    .table(t0)
                    .and_then(|x| x.field(h.field))
                    .map_or(String::new(), |f| f.name.clone());
                st.status = format!("{} {} — {name}", t("Record"), h.pos + 1);
                st.last_at = record_id(self, records.get(h.pos)).map(|id| (o, id, entered));
                st.last = Some(h);
            }
            // APP-12 v1.1 §2.5: no match shows nothing; the dialog
            // stays as it was.
            None => st.last = None,
        }
    }

    /// The question of a step « With dialog: On », as its menu command asks
    /// it (SCR-13 v1.6, SCR-14 v1.1); the answer once given.
    pub(crate) fn step_question(
        &mut self,
        ctx: &egui::Context,
        ask: &script::Ask,
    ) -> Option<script::Answer> {
        use script::{Answer, Ask};
        let yes = match ask {
            Ask::Revert => crate::browse::revert_alert(ctx, "step_revert")?,
            Ask::Relookup { field, records } => {
                let msg = relookup_text(field, *records);
                confirm_alert(ctx, "step_relookup", &msg, "OK")?
            }
            Ask::Replace {
                field,
                current,
                choice,
            } => return self.replace_step_ui(ctx, *field, current, choice),
            Ask::ReplaceAll {
                q,
                current_only,
                current_field,
                dir,
            } => {
                let st = FindDialog {
                    q: q.clone(),
                    current_only: *current_only,
                    current_field: *current_field,
                    dir: *dir,
                    ..FindDialog::new()
                };
                confirm_alert(ctx, "step_replace_all", &replace_all_question(&st), "OK")?
            }
        };
        Some(if yes {
            Answer::Continue
        } else {
            Answer::Cancel
        })
    }

    /// Replace Field Contents' dialog for the step, its own choice
    /// preselected.
    fn replace_step_ui(
        &mut self,
        ctx: &egui::Context,
        field: (u32, u32),
        current: &str,
        choice: &script::ReplaceChoice,
    ) -> Option<script::Answer> {
        use script::ReplaceHow as How;
        fn names(db: &engine::Database) -> script::text::Names<'_> {
            script::text::Names { db, scripts: &[] }
        }
        let own = choice.calc.as_ref().zip(self.doc.as_ref());
        let source = own.map_or(String::new(), |(c, d)| {
            crate::fr_names::display(&names(&d.db).calc(c))
        });
        let (table, shown_initial) = {
            let db = &self.doc.as_ref()?.db;
            let t = db.table_of(field.0).map_or(0, |t| t.id);
            (t, db.edit_text(t, field.1, &choice.initial))
        };
        let st = self.active.as_mut()?.replace.take();
        let mut st = st.unwrap_or_else(|| ReplaceContents {
            field: Some(field),
            rep: 1,
            kind: match choice.how {
                How::Current => 0,
                How::Serial => 1,
                How::Calc => 2,
            },
            value: current.to_string(),
            // The step tells.
            no_value: None,
            initial: shown_initial,
            increment: choice.increment.to_string(),
            update: choice.update,
            calc: source.clone(),
            auto_enter: choice.auto_enter,
            calc_edit: None,
        });
        let mut done = self.replace_dialog(ctx, "step_replace", &mut st);
        let (mut calc, mut typed) = (choice.calc.clone(), choice.typed);
        // The step's own formula stays as stored when the user left it.
        if done == Some(true) && st.kind == 2 && st.calc != source {
            let db = &self.doc.as_ref()?.db;
            match names(db).compile_typed(&crate::fr_names::english(&st.calc)) {
                Ok(c) => (calc, typed) = (Some(c), true),
                Err(e) => {
                    self.messages.push((String::new(), i18n::calc_error(&e)));
                    done = None;
                }
            }
        }
        let Some(yes) = done else {
            self.active.as_mut()?.replace = Some(st);
            return None;
        };
        if !yes {
            return Some(script::Answer::Cancel);
        }
        let db = &self.doc.as_ref()?.db;
        let initial = match db.retyped(table, field.1, &choice.initial, &st.initial) {
            Err(e) if st.kind == 1 => {
                self.messages.push((String::new(), crate::refusal_text(&e)));
                self.active.as_mut()?.replace = Some(st);
                return None;
            }
            v => v.unwrap_or_default(),
        };
        Some(script::Answer::Replace(script::ReplaceChoice {
            how: match st.kind {
                0 => How::Current,
                1 => How::Serial,
                _ => How::Calc,
            },
            increment: st.increment.trim().parse().unwrap_or(1),
            initial,
            update: st.update,
            calc,
            typed,
            auto_enter: st.auto_enter,
        }))
    }

    /// « Remplacer le contenu de la rubrique » at VIS-51's rectangles: a
    /// 380 × 298 px WPF dialog; *Définir…* opens the calculation. Whether
    /// the user agreed, once he answered.
    fn replace_dialog(
        &mut self,
        ctx: &egui::Context,
        key: &'static str,
        st: &mut ReplaceContents,
    ) -> Option<bool> {
        use crate::wpf::{self, INK, INK_OFF, at};
        let fields = self.importable(st.field.map(|f| Occ(f.0)));
        let n = self.occ().map_or(0, |o| self.found(o).len());
        let mut done = None;
        let name = fields
            .iter()
            .find(|f| Some(f.0) == st.field.map(|x| x.1))
            .map_or(String::new(), |f| f.1.clone());
        let db = self.doc.as_ref().map(|d| &d.db);
        let title = t("Replace Field Contents");
        let shut = wpf::dialog(ctx, key, title, [380.0, 298.0], |ui| {
            let o = wpf::origin(ui);
            let (q, shown) = if i18n::french() {
                (
                    format!(
                        "Dans les {n} enregistrements en cours d'utilisation, remplacer définitivement le contenu de la rubrique \"{name}\"?"
                    ),
                    format!(
                        "Dans les {n} enregistrements en cours d'utilisation, remplacer
définitivement le contenu de la rubrique \"{name}\"?"
                    ),
                )
            } else {
                let q = script::replace_question(&name, n);
                (q.clone(), q)
            };
            wpf::para_lines(ui, at(o, [11.0, 39.0, 360.0, 30.0]), &q, &shown);
            let value = match (db, st.field) {
                (Some(d), Some((to, f))) => {
                    d.edit_text(d.table_of(to).map_or(0, |t| t.id), f, &st.value)
                }
                _ => st.value.clone(),
            };
            let current = if i18n::french() {
                format!("Remplacer par\u{a0}: \"{value}\"")
            } else {
                format!("Replace with: \"{value}\"")
            };
            // REC-D4 R13: a text or number field only.
            let numbered = db.zip(st.field).is_none_or(|(d, (to, f))| {
                let t = d.table_of(to).map_or(0, |t| t.id);
                engine::replace::takes_serials(d, t, f)
            });
            if wpf::radio(ui, o, 13.0, 89.0, &current, st.kind == 0, true) {
                st.kind = 0;
            }
            if wpf::radio(
                ui,
                o,
                13.0,
                115.0,
                t("Replace with serial numbers:"),
                st.kind == 1,
                numbered,
            ) {
                st.kind = 1;
            }
            let serial = st.kind == 1 && numbered;
            let ink = if serial { INK } else { INK_OFF };
            for (y, label, v) in [
                (139.0, t("Initial value:"), &mut st.initial),
                (165.0, t("Increment by:"), &mut st.increment),
            ] {
                let w = wpf::width(ui, label);
                wpf::text(ui, o, 106.0 - w, y + 4.0, label, ink);
                wpf::text_box(ui, at(o, [116.0, y, 255.0, 22.0]), v, label, serial);
            }
            let upd = t("Update serial number in Entry Options");
            wpf::check(ui, o, 29.0, 193.0, upd, &mut st.update, serial);
            if wpf::radio(
                ui,
                o,
                13.0,
                226.0,
                t("Replace with calculated result:"),
                st.kind == 2,
                true,
            ) {
                st.kind = 2;
            }
            if wpf::button(
                ui,
                at(o, [231.0, 222.0, 60.0, 22.0]),
                t("Specify..."),
                true,
                false,
            )
            .clicked()
            {
                st.kind = 2;
                st.calc_edit = Some((
                    db.and_then(|d| d.occurrences.first()).map_or(0, |x| x.id),
                    String::new(),
                ));
            }
            wpf::separator(ui, at(o, [16.0, 257.0, 350.0, 1.0]));
            let auto = t("Perform auto-enter options while replacing");
            wpf::check(ui, o, 13.0, 267.0, auto, &mut st.auto_enter, true);
            let ok = st.field.is_some();
            if wpf::button(
                ui,
                at(o, [194.0, 298.0, 70.0, 22.0]),
                t("Replace"),
                ok,
                false,
            )
            .clicked()
            {
                done = Some(true);
            }
            if wpf::button(
                ui,
                at(o, [281.0, 298.0, 70.0, 22.0]),
                t("Cancel"),
                true,
                true,
            )
            .clicked()
            {
                done = Some(false);
            }
            // The calculation, over this dialog.
            if let (Some((to, search)), Some(db)) = (st.calc_edit.as_mut(), db) {
                let mut close = false;
                let shut = wpf::dialog(
                    ui.ctx(),
                    "m8_replace_calc",
                    crate::tr("Specify Calculation"),
                    [660.0, 420.0],
                    |ui| {
                        egui::Frame::NONE.inner_margin(10).show(ui, |ui| {
                            crate::workspace::calc_editor(ui, db, to, search, &mut st.calc);
                            if ui.button("OK").clicked() {
                                close = true;
                            }
                        });
                    },
                );
                if shut || close {
                    st.calc_edit = None;
                }
            }
        });
        if shut {
            done = Some(false);
        }
        done
    }

    /// Records › Replace Field Contents…, for the field last in use.
    fn replace_contents_ui(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.m8.replace.take() else {
            return;
        };
        match self.replace_dialog(ctx, "m8_replace", &mut st) {
            None => self.m8.replace = Some(st),
            Some(false) => {}
            Some(true) if st.kind == 0 && st.no_value.is_some() => match st.no_value {
                Some(101) => {
                    let msg = crate::debugger::t("Record is missing");
                    self.messages.push((String::new(), msg.to_string()));
                }
                _ => self.deny(),
            },
            Some(true) => {
                let (Some(o), Some((fto, field))) = (self.occ(), st.field) else {
                    return;
                };
                let (to, found) = (o.0, self.found(o).clone());
                let sort: Vec<u32> = self.sort_of(o).iter().map(|k| k.0).collect();
                let Some(d) = self.doc.as_ref() else { return };
                let Some(tb) = d.db.table_of(fto).map(|t| t.id) else {
                    return;
                };
                // Typed: in the system's form, as in the field.
                let initial = match d.db.entered_text(tb, field, &st.initial) {
                    Err(e) if st.kind == 1 => {
                        return self.messages.push((String::new(), crate::refusal_text(&e)));
                    }
                    v => v.unwrap_or_default(),
                };
                // CAL-01 §2.5: a formula that does not compile (or none) is
                // refused, the dialog stays.
                let mut source = String::new();
                if st.kind == 2 {
                    let typed = crate::fr_names::english(&st.calc);
                    let names = script::text::Names {
                        db: &d.db,
                        scripts: &[],
                    };
                    let read = script::text::typed(&typed, &d.db)
                        .and_then(|s| fmp12::calc::compile(&s, to, &names).map(|_| s));
                    match read {
                        Ok(s) => source = s,
                        Err(e) => {
                            self.messages.push((String::new(), i18n::calc_error(&e)));
                            self.m8.replace = Some(st);
                            return;
                        }
                    }
                }
                let with = match st.kind {
                    0 => ReplaceWith::Value(st.value.clone()),
                    1 => ReplaceWith::Serial {
                        initial,
                        increment: st.increment.trim().parse().unwrap_or(1),
                        update_entry: st.update,
                    },
                    _ => ReplaceWith::Calc { source, to },
                };
                // The found set's records, or all those related to them.
                let records = engine::replace::replaced_records(&d.db, to, &found, fto);
                let auto = st.auto_enter;
                let replace = |db: &mut engine::Database| {
                    let f = (fto, engine::rep_key(field, st.rep));
                    let found = engine::FoundSet {
                        table: db.table_of(to).map_or(0, |t| t.id),
                        records: &found,
                        sort: &sort,
                    };
                    engine::replace::replace_from_layout(db, to, found, &records, f, &with, auto)
                };
                let mut done = Ok(0);
                if fmp12::graph::external_source(tb).is_some() {
                    let changed: Vec<usize> = records.iter().map(|x| x.1).collect();
                    self.bulk_foreign(tb, &changed, true, |db| done = replace(db));
                } else if let Some(d) = self.doc.as_mut() {
                    done = replace(&mut d.db);
                    self.dirty |= done.is_ok();
                }
                // The refused action's own alert says it.
                if let Err(e) = done.map(|_| ()).or_else(|e| match e.as_str() {
                    engine::DENIED_MESSAGE => Ok(()),
                    _ => Err(e),
                }) {
                    self.messages.push((String::new(), e));
                }
            }
        }
    }

    /// Définir l'ordre d'importation at VIS-19's rectangles: a 944 × 541
    /// px WPF dialog.
    fn import_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, INK_OFF, at};
        use egui::{Sense, Stroke, vec2};
        let Some(mut imp) = self.m8.import.take() else {
            return;
        };
        // Manage Database opened from the target menu: the import waits.
        if self.manage_db.is_some() {
            imp.managing = true;
            self.m8.import = Some(imp);
            return;
        }
        if std::mem::take(&mut imp.managing) {
            self.after_manage_database(&mut imp);
        }
        let layout_to = self.occ();
        let targets = self.import_targets(layout_to);
        let fields = self.target_fields(&imp);
        // The target fields with an auto-enter option, and those that repeat.
        let table = (imp.to.filter(|_| !imp.new_table))
            .and_then(|o| Some((self.doc.as_ref()?, self.table_in(o)?)))
            .and_then(|(d, t)| d.db.table(t));
        let having = |on: &dyn Fn(&engine::Field) -> bool| -> BTreeSet<u32> {
            let all = table.iter().flat_map(|t| &t.fields);
            all.filter(|f| on(f)).map(|f| f.id).collect()
        };
        let auto = having(&has_auto_enter);
        let repeating = having(&|f| f.def.max_repetitions() > 1);
        let full = self.doc.as_ref().is_some_and(|d| d.db.full_access());
        let hosted = self.hosted();
        let mut refused = false;
        let mut not_hosted = None;
        let mut manage = false;
        let occurrence = |o: Option<Occ>| {
            let mut all = self.doc.iter().flat_map(|d| &d.db.occurrences);
            all.find(|x| Some(Occ(x.id)) == o)
                .map_or(String::new(), |x| x.name.clone())
        };
        let layout_name = occurrence(layout_to);
        let target_name = occurrence(imp.to);
        let mut done = None;
        let mut arrange = None;
        let mut reread = false;
        // The sheet the rows are of.
        let read = imp.sheet;
        let rgb = crate::chrome::rgb;
        let fr = i18n::french();
        let name = |fr_s: &'static str, en: &'static str| if fr { fr_s } else { en };
        let title = t("Import Field Mapping");
        let shut = wpf::dialog(ctx, "m8_import", title, [944.0, 541.0], |ui| {
            let o = wpf::origin(ui);
            let p = ui.painter().clone();
            let bold = [true, false];
            let s = t("Set the import order of the target fields.");
            wpf::styled(ui, at(o, [11.0, 56.0, 185.0, 65.0]), s, INK, bold);
            // The source record shown, with its arrows (IO-05 §2.4: « 0 sur
            // 0 » and greyed for ODBC).
            // The field names row is no record: not counted when the source
            // names its fields (IO-04 §2.1), counted, not shown, when they
            // are a sheet's first row (« 2 sur 78 », IO-02 §2.6; 🔸 a text
            // file's).
            let head = usize::from(imp.first != FirstRecord::Data);
            let named = !imp.tables.is_empty()
                || imp.bytes.is_empty()
                || matches!(imp.format, Format::Merge | Format::Xml | Format::Dbf);
            let counted = if named || imp.odbc { 0 } else { head };
            let total = match imp.odbc {
                true => 0,
                false => imp.rows.len().saturating_sub(head),
            };
            for (x, w, prev) in [(11.0, 27.0, true), (36.0, 26.0, false)] {
                let r = at(o, [x, 126.0, w, 25.0]);
                let on = if prev {
                    imp.sample > 0
                } else {
                    imp.sample + 1 < total
                };
                wpf::button(ui, r, "", on, false);
                let s = if prev {
                    name("Enregistrement précédent", "Previous record")
                } else {
                    name("Enregistrement suivant", "Next record")
                };
                let hit = ui.interact(r, ui.scope_id().with(s), Sense::click());
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, s));
                let c = r.center();
                let d = if prev { -1.0 } else { 1.0 };
                let ink = if on { INK } else { INK_OFF };
                p.add(egui::Shape::convex_polygon(
                    vec![
                        c + vec2(3.0 * d, 0.0),
                        c + vec2(-2.0 * d, -5.0),
                        c + vec2(-2.0 * d, 5.0),
                    ],
                    ink,
                    Stroke::NONE,
                ));
                if on && hit.clicked() {
                    imp.sample = if prev { imp.sample - 1 } else { imp.sample + 1 };
                }
            }
            let shown = if total == 0 {
                0
            } else {
                imp.sample + 1 + counted
            };
            let total = total + counted;
            let s = format!("{shown} {} {total}", t("of"));
            wpf::text(ui, o, 72.0, 131.0, &s, INK);
            // The band: the source, the action over the arrow, the target.
            let band = at(o, [207.0, 46.0, 727.0, 104.0]);
            p.rect_filled(band, 6.0, rgb(0xE3E3E3));
            crate::chrome::region(ui, band, name("bandeau Source / Cible", "Source / Target"));
            for (x, s) in [(448.0, t("SOURCE")), (655.0, t("TARGET"))] {
                let w = wpf::styled_width(ui, s, bold);
                wpf::styled(ui, at(o, [x, 62.0, w, 15.0]), s, INK, bold);
            }
            // BaseCraft's own pictures: a sheet of paper and a database.
            let paper = at(o, [453.0, 86.0, 36.0, 54.0]);
            p.rect_filled(paper, 2.0, egui::Color32::WHITE);
            p.rect_stroke(
                paper,
                2.0,
                Stroke::new(1.0, rgb(0x8A8A8A)),
                egui::StrokeKind::Inside,
            );
            if imp.odbc {
                // IO-05 §2.4: an ODBC icon (BaseCraft's own).
                p.text(
                    paper.center(),
                    egui::Align2::CENTER_CENTER,
                    "ODBC",
                    crate::chrome::font(9.0),
                    rgb(0x5A6E85),
                );
            }
            for i in (0..5).filter(|_| !imp.odbc) {
                let y = paper.top() + 12.0 + 8.0 * i as f32;
                p.hline(
                    paper.left() + 6.0..=paper.right() - 6.0,
                    y,
                    Stroke::new(1.0, rgb(0xB0B0B0)),
                );
            }
            let db = at(o, [649.0, 92.0, 44.0, 44.0]);
            p.rect_filled(db, 8.0, rgb(0x5A6E85));
            for i in 1..3 {
                p.hline(
                    db.x_range(),
                    db.top() + 14.0 * i as f32,
                    Stroke::new(1.5, rgb(0xE3E3E3)),
                );
            }
            wpf::text_right(ui, o, 436.0, 106.0, &imp.name);
            if !imp.tables.is_empty() {
                let items: Vec<_> = imp
                    .tables
                    .iter()
                    .enumerate()
                    .map(|(i, x)| (i, x.name.as_str(), i == imp.src_table))
                    .collect();
                let cur = imp
                    .tables
                    .get(imp.src_table)
                    .map_or("", |x| x.name.as_str());
                let r = at(o, [300.0, 124.0, 136.0, 22.0]);
                if let Some(i) = wpf::combo_look(ui, r, "imp_src", cur, true, &items, true) {
                    imp.src_table = i;
                    imp.rows = imp.tables[i].rows.clone();
                    imp.sample = 0;
                    arrange = Some(Arrange::Matching);
                }
            }
            // 🔸 FileMaker's own prompt for a file of several sheets.
            if imp.sheets.len() > 1 {
                let items: Vec<_> = (imp.sheets.iter().enumerate())
                    .map(|(i, x)| (i, x.as_str(), i == imp.sheet))
                    .collect();
                let cur = imp.sheets.get(imp.sheet).map_or("", |x| x.as_str());
                let r = at(o, [300.0, 124.0, 136.0, 22.0]);
                if let Some(i) = wpf::combo_look(ui, r, "imp_sheet", cur, true, &items, true) {
                    imp.sheet = i;
                    reread = true;
                }
            }
            let action = match imp.action {
                Action::Add => t("Add"),
                Action::Update => t("Update"),
                Action::Replace => t("Replace"),
            };
            let ar = at(o, [506.0, 91.0, 130.0, 44.0]);
            let w = 128.0;
            let blue = rgb(0x4AACF2);
            wpf::styled(ui, at(o, [507.0, 97.0, w, 15.0]), action, blue, bold);
            // Over its caption: a click on the caption opens the menu.
            let act = ui.interact(ar, ui.scope_id().with("imp_action"), Sense::click());
            act.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, action));
            // The blue arrow, its head on the right.
            let a = at(o, [512.0, 112.0, 118.0, 17.0]);
            p.rect_filled(
                a.with_max_x(a.right() - 12.0).shrink2(vec2(0.0, 5.0)),
                0.0,
                blue,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    a.right_center(),
                    egui::pos2(a.right() - 13.0, a.top()),
                    egui::pos2(a.right() - 13.0, a.bottom()),
                ],
                blue,
                Stroke::NONE,
            ));
            egui::Popup::menu(&act).show(|ui| {
                ui.radio_value(&mut imp.action, Action::Add, t("Add"));
                ui.label(t("Add new records"));
                // A new table has no records to update or replace.
                ui.add_enabled_ui(!imp.new_table, |ui| {
                    ui.radio_value(&mut imp.action, Action::Update, t("Update"));
                    ui.label(t(
                        "Update matching records in the found set when match fields are equal",
                    ));
                    ui.radio_value(&mut imp.action, Action::Replace, t("Replace"));
                    ui.label(t("Replace the found set's data in record order"));
                });
                ui.separator();
                ui.add_enabled(
                    imp.action != Action::Add,
                    egui::Checkbox::new(
                        &mut imp.add_remaining,
                        t("Add remaining data as new records"),
                    ),
                );
            });
            let cur = format!("{} (“{layout_name}”)", t("Current Table"));
            let new = format!("{} (\"{}\")", t("New Table"), imp.table_name());
            let shown = match imp.new_table {
                true => &new,
                false if imp.to == layout_to => &cur,
                false => &target_name,
            };
            let r = at(o, [706.0, 102.0, 212.0, 22.0]);
            let mut picked = None;
            wpf::combo_menu(ui, r, "imp_target", shown, true, true, |ui| {
                let on = |x: Option<Occ>| !imp.new_table && x == imp.to;
                if let Some(x) = layout_to
                    && ui.selectable_label(on(layout_to), &cur).clicked()
                {
                    picked = Some(Target::Occurrence(x));
                }
                ui.separator();
                let none = [(Occ(0), t("<None>").to_string(), false)];
                for (head, list) in ["Related Tables", "Unrelated Tables"].iter().zip(&targets) {
                    ui.add_enabled(false, egui::Button::selectable(false, t(head)));
                    let list = if list.is_empty() { &none[..] } else { list };
                    for (x, name, enabled) in list {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let b = egui::Button::selectable(on(Some(*x)), name);
                            if ui.add_enabled(*enabled, b).clicked() {
                                picked = Some(Target::Occurrence(*x));
                            }
                        });
                    }
                }
                ui.separator();
                if ui.selectable_label(imp.new_table, &new).clicked() {
                    picked = Some(Target::New);
                }
                ui.separator();
                let s = t("Manage Database...");
                if ui.selectable_label(false, s).clicked() {
                    picked = Some(Target::ManageDatabase);
                }
            });
            match picked {
                // Both need the account's own full access.
                Some(Target::New | Target::ManageDatabase) if !full => refused = true,
                Some(Target::New) if hosted => not_hosted = Some("New Table"),
                Some(Target::ManageDatabase) if hosted => not_hosted = Some("Manage Database..."),
                Some(Target::ManageDatabase) => manage = true,
                Some(Target::New) if !imp.new_table => {
                    imp.new_table = true;
                    imp.action = Action::Add;
                    imp.auto_off.clear();
                    arrange = Some(imp.default_order());
                }
                Some(Target::Occurrence(x)) if imp.new_table || imp.to != Some(x) => {
                    imp.new_table = false;
                    imp.to = Some(x);
                    imp.auto_off.clear();
                    arrange = Some(imp.default_order());
                }
                _ => {}
            }
            // The mapping: a header, then 24 px rows at a 25 px pitch.
            let lr = at(o, [11.0, 161.0, 924.0, 205.0]);
            wpf::list_box(ui, lr, rgb(0x828790));
            let s = name("liste de correspondance des rubriques", "Field mapping");
            crate::chrome::region(ui, lr, s);
            p.rect_filled(at(o, [12.0, 162.0, 185.0, 203.0]), 0.0, rgb(0xF0F0F0));
            crate::chrome::region(ui, at(o, [15.0, 163.0, 921.0, 24.0]), "en-tête de colonnes");
            // The header's drop-downs: the source column, the arrangement.
            let first = FirstRecord::ALL.iter().find(|x| x.0 == imp.first);
            let first = first.map_or("", |x| t(x.1));
            let order = Arrange::ALL.iter().find(|x| x.0 == imp.order);
            let order = order.map_or("", |x| t(x.1));
            for (x, w, region, shown) in [
                (15.0, 181.0, name("liste Données", "Data list"), first),
                (
                    790.0,
                    140.0,
                    name("liste Ordre précédent", "Arrange by list"),
                    order,
                ),
            ] {
                let r = at(o, [x, 164.0, w, 21.0]);
                let h = ui.interact(r, ui.scope_id().with(region), Sense::click());
                h.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, region));
                let fill = if h.hovered() { 0xE5F1FB } else { 0xEFEFEF };
                let line = Stroke::new(1.0, rgb(0xACACAC));
                p.rect(r, 0.0, rgb(fill), line, egui::StrokeKind::Inside);
                p.galley(
                    r.min + vec2(5.0, 2.0),
                    ui.painter()
                        .layout_no_wrap(shown.into(), crate::chrome::font(wpf::PX), INK),
                    INK,
                );
                let c = egui::pos2(r.right() - 9.0, r.center().y);
                let s = Stroke::new(1.0, rgb(0x606060));
                p.line_segment([c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0)], s);
                p.line_segment([c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], s);
                egui::Popup::menu(&h).show(|ui| {
                    if x < 100.0 {
                        let was = imp.first;
                        for (v, s) in FirstRecord::ALL {
                            ui.radio_value(&mut imp.first, v, t(s));
                        }
                        if was != imp.first {
                            imp.sample = 0;
                        }
                        let names = FirstRecord::Names;
                        if (was == names) != (imp.first == names) {
                            arrange = Some(imp.default_order());
                        }
                    } else {
                        for (v, s) in Arrange::ALL {
                            if ui.radio(imp.order == v, t(s)).clicked() {
                                arrange = Some(v);
                            }
                        }
                    }
                });
            }
            wpf::text_right(ui, o, 499.0, 167.0, t("Source fields"));
            wpf::text(ui, o, 507.0, 167.0, t("Mapping"), INK);
            wpf::text(ui, o, 641.0, 167.0, t("Target fields"), INK);
            let names = imp.rows.first().cloned().unwrap_or_default();
            // IO-05 §2.4: no data is previewed from ODBC.
            let sample = match imp.odbc {
                true => Vec::new(),
                false => {
                    let head = usize::from(imp.first != FirstRecord::Data);
                    imp.rows.get(imp.sample + head).cloned().unwrap_or_default()
                }
            };
            let mut rows =
                ui.new_child(egui::UiBuilder::new().max_rect(at(o, [12.0, 187.0, 922.0, 178.0])));
            egui::ScrollArea::vertical()
                .id_salt("imp_rows")
                .auto_shrink(false)
                .show(&mut rows, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let grey = rgb(0x6D6D6D);
                    for i in 0..imp.targets.len() {
                        let (r, _) = ui.allocate_exact_size(vec2(922.0, 25.0), Sense::hover());
                        let line = Stroke::new(1.0, rgb(0xDEDEDE));
                        ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);
                        let o = r.min - vec2(12.0, 187.0);
                        let v = sample.get(i).map_or("", |s| s.as_str());
                        let v: String = v.chars().take(40).collect();
                        let v = v.replace(['\r', '\n'], " ");
                        wpf::text_in(
                            ui,
                            at(o, [19.0, 191.0, wpf::width(ui, &v).min(172.0), 15.0]),
                            &v,
                            &v,
                            grey,
                        );
                        // The source field's name, else where it comes from.
                        let named = imp.first == FirstRecord::Names;
                        match names.get(i).filter(|_| named) {
                            Some(n) => {
                                wpf::text_right(ui, o, 497.0, 191.0, n);
                            }
                            None => {
                                let s = t("From source file");
                                let w = wpf::styled_width(ui, s, [false, true]);
                                wpf::styled(
                                    ui,
                                    at(o, [497.0 - w, 191.0, w, 15.0]),
                                    s,
                                    grey,
                                    [false, true],
                                );
                            }
                        }
                        let br = at(o, [510.0, 188.0, 116.0, 20.0]);
                        let (text, fill, ink) = match imp.arrows[i] {
                            Arrow::Import => (t("Import"), rgb(0x75BE48), egui::Color32::WHITE),
                            Arrow::Match => ("=", rgb(0x75BE48), egui::Color32::WHITE),
                            Arrow::Skip => (t("Don't import"), rgb(0xE1E1E1), INK),
                        };
                        ui.painter().rect_filled(br, 3.0, fill);
                        wpf::text(ui, o, 541.0, 191.0, text, ink);
                        // The mark of a menu.
                        let c = br.right_center() - vec2(10.0, 0.0);
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                c + vec2(-4.0, -2.0),
                                c + vec2(4.0, -2.0),
                                c + vec2(0.0, 2.5),
                            ],
                            ink,
                            Stroke::NONE,
                        ));
                        // Over its caption: a click on the caption is the
                        // arrow's.
                        let b =
                            ui.interact(br, ui.scope_id().with(("imp_arrow", i)), Sense::click());
                        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
                        egui::Popup::menu(&b).show(|ui| {
                            for (v, s) in [
                                (Arrow::Import, "Import this field"),
                                (Arrow::Skip, "Don't import this field"),
                                (Arrow::Match, "Match records based on this field"),
                            ] {
                                if v != Arrow::Match || imp.action == Action::Update {
                                    ui.selectable_value(&mut imp.arrows[i], v, t(s));
                                }
                            }
                        });
                        let target = fields
                            .iter()
                            .find(|f| Some(f.0) == imp.targets[i])
                            .filter(|_| !imp.new_table || imp.arrows[i] != Arrow::Skip)
                            .map_or("—", |f| f.1.as_str());
                        let w = wpf::styled_width(ui, target, bold);
                        let tr = wpf::styled(ui, at(o, [641.0, 191.0, w, 15.0]), target, INK, bold);
                        if imp.new_table {
                            continue;
                        }
                        // VIS-19 §4: orange on a field that enters itself.
                        if imp.targets[i].is_some_and(|f| auto.contains(&f)) {
                            let c = at(o, [903.0, 190.0, 18.0, 18.0]).center();
                            cog(ui.painter(), c, rgb(0xEA6A3B));
                        }
                        let was = imp.targets[i];
                        egui::Popup::menu(&tr).show(|ui| {
                            ui.selectable_value(&mut imp.targets[i], None, "—");
                            for (id, n) in &fields {
                                ui.selectable_value(&mut imp.targets[i], Some(*id), n);
                            }
                        });
                        if imp.targets[i] != was {
                            imp.order = Arrange::Custom;
                        }
                    }
                });
            // Options d'importation (always unfolded here).
            let s = t("Import Options");
            crate::chrome::region(ui, at(o, [13.0, 378.0, 141.0, 19.0]), s);
            let c = o + vec2(24.0, 388.0);
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-4.0, -2.0),
                    c + vec2(4.0, -2.0),
                    c + vec2(0.0, 2.5),
                ],
                INK,
                Stroke::NONE,
            ));
            wpf::text(ui, o, 36.0, 380.0, s, INK);
            crate::chrome::line(ui, at(o, [472.0, 398.0, 1.0, 130.0]), rgb(0xD5DFE5));
            reread |= source_options(ui, o, &mut imp);
            let s = t("Perform auto-enter options while importing");
            // The caption runs under the gear button: cut at its edge.
            // Drawn first: a click on it is the check box's.
            let clip = ui.clip_rect().intersect(at(o, [0.0, 0.0, 913.0, 600.0]));
            let mut cap =
                ui.new_child(egui::UiBuilder::new().max_rect(at(o, [507.0, 402.0, 431.0, 15.0])));
            cap.set_clip_rect(clip);
            wpf::text_in(&cap, at(o, [507.0, 402.0, 431.0, 15.0]), s, s, INK);
            wpf::check_bare(
                ui,
                at(o, [487.0, 403.0, 422.0, 15.0]),
                name(
                    "Activer les options d'entrée automatique",
                    "Perform auto-enter options",
                ),
                &mut imp.auto_enter,
                true,
            );
            gear(ui, at(o, [914.0, 476.0, 20.0, 20.0]), false);
            // *Rubriques à saisie auto*: a box per field, ticked at first.
            let on = imp.auto_enter && !auto.is_empty();
            let g = gear(ui, at(o, [914.0, 403.0, 20.0, 20.0]), on);
            if on {
                let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
                egui::Popup::menu(&g).close_behavior(stay).show(|ui| {
                    ui.label(name("Rubriques à saisie auto", "Auto-Enter Fields"));
                    for (id, n) in fields.iter().filter(|f| auto.contains(&f.0)) {
                        let mut on = !imp.auto_off.contains(id);
                        if ui.checkbox(&mut on, n).changed() {
                            match on {
                                true => imp.auto_off.remove(id),
                                false => imp.auto_off.insert(*id),
                            };
                        }
                    }
                });
            }
            let s =
                t("Examples: serial number, creation timestamp, modification timestamp, lookups.");
            wpf::para(ui, at(o, [507.0, 418.0, 392.0, 30.0]), s);
            // ponytail: external container storage and exact numbers do
            // not apply to text sources: greyed, as FileMaker shows them.
            let mut off = false;
            for (y, w, n, s) in [
                (
                    456.0,
                    447.0,
                    name("Conserver le stockage", "Keep external storage"),
                    t("Keep external container storage"),
                ),
                (
                    476.0,
                    422.0,
                    name("Préserver les numéros", "Preserve numbers"),
                    t("Preserve numbers as exact text in Text fields"),
                ),
            ] {
                wpf::check_bare(ui, at(o, [487.0, y, w, 15.0]), n, &mut off, false);
                let dy = if y < 460.0 { 455.0 } else { 476.0 };
                wpf::text(ui, o, 507.0, dy, s, rgb(0x6D6D6D));
            }
            wpf::text(ui, o, 487.0, 509.0, t("Repeating fields:"), INK);
            let keep = t("Keep values in the original record");
            let split = t("Split values into separate records");
            let items = [(false, keep, !imp.split), (true, split, imp.split)];
            let r = at(o, [623.0, 506.0, 301.0, 21.0]);
            let cur = if imp.split { split } else { keep };
            // IO-04 §2.1a: greyed when no target field repeats.
            let on = (imp.targets.iter().zip(&imp.arrows))
                .any(|(f, a)| *a != Arrow::Skip && f.is_some_and(|f| repeating.contains(&f)));
            if let Some(v) = wpf::combo(ui, r, "imp_split", cur, on, &items) {
                imp.split = v;
            }
            if wpf::button(
                ui,
                at(o, [775.0, 540.0, 75.0, 22.0]),
                t("Import"),
                true,
                true,
            )
            .clicked()
            {
                done = Some(true);
            }
            if wpf::button(
                ui,
                at(o, [860.0, 540.0, 75.0, 22.0]),
                t("Cancel"),
                true,
                false,
            )
            .clicked()
            {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        if let Some(what) = not_hosted {
            self.remote_refuses(t(what));
        }
        if refused {
            let msg = crate::security_ui::denied().to_string();
            self.messages.push((String::new(), msg));
        }
        if reread {
            let rows = match imp.sheets.get(imp.sheet) {
                Some(s) => {
                    let read = engine::import::xlsx_cells(&imp.bytes, Some(s));
                    read.map(|(rows, texts)| {
                        imp.text_cells = texts;
                        rows
                    })
                }
                None => {
                    engine::import::read_rows_in(imp.format, &imp.bytes, imp.charset, imp.delimiter)
                }
            };
            match rows {
                Ok(rows) => {
                    imp.rows = rows;
                    imp.sample = 0;
                    arrange = Some(imp.order);
                }
                Err(e) => {
                    self.error = Some(e);
                    imp.sheet = read;
                }
            }
        }
        if imp.action != Action::Update {
            for a in imp.arrows.iter_mut().filter(|a| **a == Arrow::Match) {
                *a = Arrow::Import;
            }
        }
        if let Some(order) = arrange {
            self.arrange(&mut imp, order);
        }
        if done == Some(true) {
            let matched = |(f, a): (&Option<u32>, &Arrow)| f.is_some() && *a == Arrow::Match;
            if imp.action == Action::Update && !imp.targets.iter().zip(&imp.arrows).any(matched) {
                let msg = t(NO_MATCH_FIELD).to_string();
                self.messages.push((t("Import Records").to_string(), msg));
                done = None;
            } else if !self.commit_windows_unasked() {
                // The open record's alert first; the dialog stays.
                done = None;
            }
        }
        match done {
            None => self.m8.import = Some(imp),
            Some(false) => {}
            Some(true) => self.run_import(&imp),
        }
        if manage {
            self.open_manage_database();
        }
    }

    /// Ordre d'exportation des rubriques at VIS-20's rectangles: a
    /// 582 × 380 px WPF dialog.
    fn export_ui(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, ROW_INK, at};
        let Some(mut ex) = self.m8.export.take() else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let to0 = ex.to;
        let label = |to: u32, f: u32| -> String {
            let Some(tbl) = d.db.table_of(to) else {
                return String::new();
            };
            let name = tbl.field(f).map_or("", |x| x.name.as_str());
            if to == to0 {
                name.to_string()
            } else {
                let o = d.db.occurrences.iter().find(|o| o.id == to);
                format!("{}::{name}", o.map_or("", |o| o.name.as_str()))
            }
        };
        // As the Sort dialog's (FND-04 §2.1): the layout, its table, then
        // the occurrences related to it, by whatever path.
        let mut tos = vec![0, ex.to];
        tos.extend(&ex.related);
        let layout = d.layouts.get(self.layout);
        let layout_name = layout.map_or("", |l| l.name.as_str());
        let occ_name = |to: u32| {
            if to == 0 {
                // As FileMaker shows it (VIS-20): two spaces, then one.
                return format!("{} (“  {layout_name} ”)", t("Current Layout"));
            }
            let name = (d.db.occurrences.iter())
                .find(|o| o.id == to)
                .map_or(String::new(), |o| o.name.clone());
            if to == to0 {
                return format!("{} (“  {name} ”)", t("Current Table"));
            }
            name
        };
        let on_layout = layout.is_some_and(|l| l.objects.iter().any(|o| o.field.is_some()));
        if ex.browse == 0 && !on_layout {
            ex.browse = ex.to;
        }
        let browse_to = ex.browse;
        // The current layout: the fields on it, the related ones after.
        // 🔸 VIS-20 shows Id, Nom, NomMaj, then the portal's: by name.
        let mut available: Vec<(u32, u32)> = if browse_to == 0 {
            let mut v: Vec<(u32, u32)> = layout
                .map(|l| {
                    l.objects
                        .iter()
                        .filter_map(|o| o.field)
                        .map(|(to, f, _)| ((to & 0xFFF) as u32, f as u32))
                        .collect()
                })
                .unwrap_or_default();
            v.sort_by_key(|&(to, f)| (to != ex.to, label(to, f).to_lowercase()));
            v.dedup();
            v
        } else {
            d.db.table_of(browse_to).map_or(Vec::new(), |t| {
                t.fields.iter().map(|f| (browse_to, f.id)).collect()
            })
        };
        available.retain(|&(to, f)| {
            d.db.table_of(to)
                .and_then(|t| t.field(f))
                .is_some_and(|f| f.data_type != fmp12::schema::DataType::Container)
        });
        // Ticked « Group by » fields, a summary field comes with its
        // subtotals: « summary by G ».
        let sort: Vec<u32> = self.current_sort().iter().map(|k| k.0).collect();
        let entries = |ex: &Export, (to, f): (u32, u32)| -> Vec<(u32, u32, Option<u32>)> {
            let field = d.db.table_of(to).and_then(|t| t.field(f));
            let summary = to == to0 && field.is_some_and(|f| f.kind == FieldKind::Summary);
            let by = sort.iter().zip(&ex.group).filter(|g| summary && *g.1);
            let by = by.map(|g| (to, f, Some(*g.0)));
            let all = by.chain([(to, f, None)]);
            all.filter(|e| !ex.fields.contains(e)).collect()
        };
        let sort_names: Vec<String> = self
            .current_sort()
            .iter()
            .map(|(f, _)| label(ex.to, *f))
            .collect();
        let mut done = None;
        let title = t("Specify Field Order for Export");
        let shut = wpf::dialog(ctx, "m8_export", title, [582.0, 380.0], |ui| {
            let o = wpf::origin(ui);
            let intro = t(
                "Select and move fields to export. To group data, select the fields to group by before moving other fields.",
            );
            wpf::para(ui, at(o, [7.0, 32.0, 561.0, 30.0]), intro);
            let items: Vec<(u32, String, bool)> = tos
                .iter()
                .map(|&to| (to, occ_name(to), to == browse_to))
                .collect();
            let items: Vec<_> = items
                .iter()
                .map(|(v, s, on)| (*v, s.as_str(), *on))
                .collect();
            let r = at(o, [8.0, 73.0, 195.0, 21.0]);
            if let Some(to) =
                wpf::combo_look(ui, r, "exp_to", &occ_name(browse_to), true, &items, true)
            {
                ex.browse = to;
            }
            let line = crate::chrome::rgb(0x828790);
            // The fields: 20 px rows, names 12 px in.
            let lr = at(o, [8.0, 97.0, 195.0, 230.0]);
            wpf::list_box(ui, lr, line);
            let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(lr.shrink(1.0)));
            egui::ScrollArea::vertical()
                .id_salt("exp_left")
                .auto_shrink(false)
                .show(&mut rows, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    ui.add_space(2.0);
                    for &k in &available {
                        let (r, _) = ui.allocate_exact_size(
                            egui::vec2(lr.width() - 2.0, 20.0),
                            egui::Sense::hover(),
                        );
                        if ex.pick == Some(k) {
                            ui.painter()
                                .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
                        }
                        let o = r.min - egui::vec2(9.0, 100.0);
                        let row = wpf::row(ui, r, k);
                        let s = label(k.0, k.1);
                        let name = wpf::text(ui, o, 20.0, 101.0, &s, ROW_INK);
                        if row.clicked() || name.clicked() {
                            ex.pick = Some(k);
                        }
                        if row.double_clicked() || name.double_clicked() {
                            let add = entries(&ex, k);
                            ex.fields.extend(add);
                        }
                    }
                });
            let b = |y: f32| at(o, [215.0, y, 90.0, 22.0]);
            let add = ex.pick.map_or(Vec::new(), |k| entries(&ex, k));
            if wpf::button(ui, b(189.0), t("Move"), !add.is_empty(), false).clicked() {
                ex.fields.extend(add);
            }
            if wpf::button(ui, b(216.0), t("Move All"), true, false).clicked() {
                for &k in &available {
                    let add = entries(&ex, k);
                    ex.fields.extend(add);
                }
            }
            let any = !ex.fields.is_empty();
            if wpf::button(ui, b(243.0), t("Clear All"), any, false).clicked() {
                ex.fields.clear();
            }
            // Group by: the sort fields, else « (Non triées) » in bold.
            wpf::text(ui, o, 317.0, 79.0, t("Group by"), INK);
            let gr = at(o, [317.0, 97.0, 255.0, 61.0]);
            wpf::list_box(ui, gr, line);
            crate::chrome::region(ui, gr, "liste Grouper par");
            if sort_names.is_empty() {
                let s = t("(Unsorted)");
                let w = wpf::styled_width(ui, s, [true, false]);
                wpf::styled(ui, at(o, [329.0, 101.0, w, 15.0]), s, INK, [true, false]);
            }
            let list =
                |ui: &mut egui::Ui, r: egui::Rect, id: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                    let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(1.0)));
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .auto_shrink(false)
                        .show(&mut rows, |ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            add(ui);
                        });
                };
            list(ui, gr, "exp_group", &mut |ui| {
                for (n, g) in sort_names.iter().zip(&mut ex.group) {
                    let size = egui::vec2(ui.available_width(), 18.0);
                    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    wpf::check(ui, r.min, 3.0, 3.0, n, g, true);
                }
            });
            // The export order: ⬍ handles drag a row up or down.
            wpf::text(ui, o, 317.0, 167.0, t("Field export order"), INK);
            let er = at(o, [317.0, 185.0, 255.0, 143.0]);
            wpf::list_box(ui, er, line);
            crate::chrome::region(ui, er, "liste Ordre d'exportation");
            let mut remove = None;
            let mut moved = None;
            list(ui, er, "exp_order", &mut |ui| {
                ui.add_space(1.0);
                let top = ui.cursor().top();
                for (i, &(to, f, by)) in ex.fields.iter().enumerate() {
                    let size = egui::vec2(ui.available_width(), 20.0);
                    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    let hr = at(r.min, [2.0, 2.0, 16.0, 16.0]);
                    let h =
                        ui.interact(hr, ui.scope_id().with(("exp_drag", i)), egui::Sense::drag());
                    wpf::handle(ui, hr, INK);
                    if h.drag_stopped()
                        && let Some(p) = h.interact_pointer_pos()
                    {
                        let j = ((p.y - top) / 20.0).floor().max(0.0) as usize;
                        moved = Some((i, j.min(ex.fields.len() - 1)));
                    }
                    let mut s = label(to, f);
                    if let Some(t) = d.db.table_of(to) {
                        s = engine::export::name_by(t, s, by);
                    }
                    let name = wpf::text(ui, r.min, 22.0, 2.0, &s, ROW_INK);
                    // Double-click takes a field out, as in FileMaker.
                    if wpf::row(ui, r, ("exp_row", i)).double_clicked() || name.double_clicked() {
                        remove = Some(i);
                    }
                }
            });
            if let Some((i, j)) = moved {
                let k = ex.fields.remove(i);
                ex.fields.insert(j, k);
            }
            if let Some(i) = remove {
                ex.fields.remove(i);
            }
            // Options: the character set and the layout's formatting.
            wpf::group(ui, o, [8.0, 334.0, 333.0, 66.0], t("Options"), wpf::BG);
            use Format::{Csv, Dbf, Fmp12, Merge, Tab};
            let has_charset = matches!(ex.format, Csv | Tab | Merge | Dbf);
            wpf::text(ui, o, 17.0, 354.0, t("Output file character set:"), INK);
            let cs: Vec<_> = Charset::ALL
                .iter()
                .map(|&c| (c, c.label(), c == ex.charset))
                .collect();
            let r = at(o, [126.0, 351.0, 195.0, 21.0]);
            if let Some(c) = wpf::combo(ui, r, "exp_cs", ex.charset.label(), has_charset, &cs) {
                ex.charset = c;
            }
            // FileMaker dims the formatting option for DBF (and FileMaker Pro).
            let can_format = !matches!(ex.format, Dbf | Fmp12);
            let s = t("Apply current layout's data formatting");
            wpf::check(ui, o, 17.0, 378.0, s, &mut ex.formatted, can_format);
            // The type: in the save dialog on the desktop (as FileMaker
            // asks it before); here in the browser, which has none.
            #[cfg(target_arch = "wasm32")]
            {
                wpf::text(ui, o, 350.0, 354.0, t("Type:"), INK);
                let fs: Vec<_> = EXPORT_FORMATS
                    .iter()
                    .map(|&f| (f, format_name(f), f == ex.format))
                    .collect();
                let r = at(o, [390.0, 351.0, 182.0, 21.0]);
                if let Some(f) = wpf::combo(ui, r, "exp_fmt", format_name(ex.format), true, &fs) {
                    ex.format = f;
                    ex.charset = Charset::WindowsAnsi;
                }
            }
            if wpf::button(
                ui,
                at(o, [407.0, 378.0, 79.0, 22.0]),
                t("Export"),
                any,
                true,
            )
            .clicked()
            {
                done = Some(true);
            }
            if wpf::button(
                ui,
                at(o, [493.0, 378.0, 79.0, 22.0]),
                t("Cancel"),
                true,
                false,
            )
            .clicked()
            {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match done {
            None => self.m8.export = Some(ex),
            Some(false) => {}
            Some(true) => self.write_export(ctx, ex),
        }
    }
}

/// A file path or HTTP URL with a Specify… button that picks a file.
/// The bytes of a file, or of an `http://` or `https://` URL (GET).
#[cfg(not(target_arch = "wasm32"))]
fn fetch(src: &str) -> Result<Vec<u8>, String> {
    remote::http::read(src)
}

#[cfg(target_arch = "wasm32")]
fn fetch(src: &str) -> Result<Vec<u8>, String> {
    Err(format!("{src}: not available in the browser"))
}

/// The character set and field delimiter of a text source at VIS-19's
/// rectangles (capture pixels from `o`); true when one changed (the rows
/// are then read again).
/// The OK / Cancel row: `Some(true)` OK, `Some(false)` Cancel.
fn ok_cancel(ui: &mut egui::Ui, ok: &str, enabled: bool) -> Option<bool> {
    let mut done = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        if ui.button(t("Cancel")).clicked() {
            done = Some(false);
        }
        if ui.add_enabled(enabled, egui::Button::new(ok)).clicked() {
            done = Some(true);
        }
    });
    done
}

/// « Sélectionner la source des données ODBC » (IO-05 §2.1).
/// *Continuer…* goes on to the account; `Some(false)`: cancelled.
fn source_ui(ui: &mut egui::Ui, od: &mut OdbcDialog) -> Option<bool> {
    ui.strong(t("Select ODBC Data Source"));
    ui.label(t(
        "Select one of the data sources configured on your computer.",
    ));
    egui::ScrollArea::vertical()
        .max_height(200.0)
        .show(ui, |ui| {
            egui::Grid::new("m8_odbc_dsns")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(t("Data Source Name"));
                    ui.strong(t("Driver"));
                    ui.end_row();
                    for (name, driver) in &od.dsns {
                        if ui.selectable_label(od.dsn == *name, name).clicked() {
                            od.dsn = name.clone();
                        }
                        ui.label(driver);
                        ui.end_row();
                    }
                });
        });
    ui.label(t(ODBC_NOTE));
    let ok = od.dsns.iter().any(|d| d.0 == od.dsn);
    match ok_cancel(ui, t("Continue…"), ok) {
        Some(true) => {
            od.login = true;
            None
        }
        x => x,
    }
}

/// « Connecter à "<DSN>" » (IO-05 §2.2): *OK* connects.
fn login_ui(ui: &mut egui::Ui, od: &mut OdbcDialog) -> Option<bool> {
    ui.strong(format!("{} \"{}\"", t("Connect to"), od.dsn));
    ui.label(format!("{} \"{}\".", t(ODBC_LOGIN), od.dsn));
    egui::Grid::new("m8_odbc_login")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label(t("User:"));
            ui.text_edit_singleline(&mut od.user);
            ui.end_row();
            ui.label(t("Password:"));
            ui.add(egui::TextEdit::singleline(&mut od.password).password(true));
            ui.end_row();
        });
    ui.checkbox(&mut od.save, t("Save user name and password"));
    ok_cancel(ui, "OK", true)
}

/// « Générateur de requête SQL pour "<DSN>" » (IO-05 §2.3): the SELECT,
/// WHERE and ORDER BY tabs write into the query; *Exécuter* runs it.
fn builder_ui(ui: &mut egui::Ui, od: &mut OdbcDialog) -> Option<bool> {
    use fmstore::odbcimport::{self as oi, Operand};
    let cat = od.catalog.clone().unwrap_or_default();
    let b = &mut od.b;
    let col = |(t, c): (usize, usize)| {
        let (tn, cols) = cat.get(t)?;
        Some(oi::column(tn, cols.get(c)?))
    };
    // Columns already in the query, as `"t"."c"`.
    let selected: Vec<String> = cat
        .iter()
        .flat_map(|(tn, cs)| cs.iter().map(|c| oi::column(tn, c)))
        .filter(|c| od.sql.contains(c.as_str()))
        .collect();
    ui.strong(format!("{} \"{}\"", t("SQL Query Builder for"), od.dsn));
    ui.horizontal(|ui| {
        for (i, n) in ["SELECT", "WHERE", "ORDER BY"].into_iter().enumerate() {
            ui.selectable_value(&mut b.tab, i as u8, n);
        }
    });
    ui.separator();
    let tables: Vec<&str> = cat.iter().map(|x| x.0.as_str()).collect();
    // A table and one of its columns, in two lists.
    let pick = |ui: &mut egui::Ui, id: &str, at: &mut (usize, usize), only: bool| {
        egui::ComboBox::from_id_salt((id, "t"))
            .selected_text(tables.get(at.0).copied().unwrap_or(""))
            .show_ui(ui, |ui| {
                for (i, n) in tables.iter().enumerate() {
                    ui.selectable_value(&mut at.0, i, *n);
                }
            });
        let tn = tables.get(at.0).copied().unwrap_or("");
        // « Afficher uniquement les colonnes sélectionnées »: those in the
        // query.
        let shown = |c: &String| !only || selected.contains(&oi::column(tn, c));
        let cols = cat.get(at.0).map_or(&[][..], |x| &x.1[..]);
        egui::ComboBox::from_id_salt((id, "c"))
            .selected_text(cols.get(at.1).map_or("", |c| c.as_str()))
            .show_ui(ui, |ui| {
                for (i, n) in cols.iter().enumerate().filter(|x| shown(x.1)) {
                    ui.selectable_value(&mut at.1, i, n);
                }
            });
    };
    let mut insert = None;
    match b.tab {
        0 => {
            ui.columns(2, |c| {
                c[0].label(t("Tables"));
                c[1].label(t("Columns"));
                egui::ScrollArea::vertical()
                    .id_salt("odbc_tables")
                    .max_height(140.0)
                    .show(&mut c[0], |ui| {
                        for (i, n) in tables.iter().enumerate() {
                            if ui.selectable_value(&mut b.table, i, *n).clicked() {
                                b.column = None;
                            }
                        }
                    });
                // IO-05 §2.3: in alphabetical order (engine::odbc::catalog).
                let cols = cat.get(b.table).map_or(&[][..], |x| &x.1[..]);
                egui::ScrollArea::vertical()
                    .id_salt("odbc_cols")
                    .max_height(140.0)
                    .show(&mut c[1], |ui| {
                        for (i, n) in cols.iter().enumerate() {
                            ui.selectable_value(&mut b.column, Some(i), n);
                        }
                    });
            });
            let tc = cat
                .get(b.table)
                .and_then(|(tn, cs)| Some((tn, cs.get(b.column?)?)));
            if let Some((tn, c)) = tc {
                insert = Some(oi::add_column(&od.sql, tn, c));
            }
        }
        1 => {
            ui.horizontal(|ui| {
                ui.label(t("Table.Column"));
                pick(ui, "odbc_lhs", &mut b.lhs, b.only_selected);
                ui.label(t("Operator"));
                egui::ComboBox::from_id_salt("odbc_op")
                    .selected_text(t(OPERATORS[b.op].0))
                    .show_ui(ui, |ui| {
                        for (i, o) in OPERATORS.iter().enumerate() {
                            ui.selectable_value(&mut b.op, i, t(o.0));
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.by_column, true, t("Column"));
                pick(ui, "odbc_rhs", &mut b.rhs, b.only_selected);
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.by_column, false, t("Value"));
                ui.text_edit_singleline(&mut b.values.0);
                if OPERATORS[b.op].0 == "between" {
                    ui.text_edit_singleline(&mut b.values.1);
                }
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.or, false, "AND");
                ui.radio_value(&mut b.or, true, "OR");
            });
            ui.checkbox(&mut b.only_selected, t("Show only selected columns"));
            let rhs = match b.by_column {
                true => col(b.rhs).map(Operand::Column),
                false => Some(Operand::Values(b.values.0.clone(), b.values.1.clone())),
            };
            if let (Some(lhs), Some(rhs)) = (col(b.lhs), rhs) {
                let v = match &rhs {
                    Operand::Values(v, _) => v.replace('\'', "''"),
                    Operand::Column(c) => c.clone(),
                };
                let cond = match OPERATORS[b.op] {
                    (_, Some(op)) => oi::condition(&lhs, op, &rhs),
                    ("ends with", None) => format!("{lhs} LIKE '%{v}'"),
                    _ => format!("{lhs} IS NOT NULL"),
                };
                let joiner = if b.or { "OR" } else { "AND" };
                insert = Some(oi::add_condition(&od.sql, &cond, joiner));
            }
        }
        _ => {
            ui.columns(2, |c| {
                c[0].label(t("Columns"));
                for s in &selected {
                    c[0].selectable_value(&mut b.pick, Some(s.clone()), s);
                }
                c[1].label(t("Order By"));
                for (s, desc) in &b.order {
                    let d = if *desc { " ↓" } else { "" };
                    c[1].label(format!("{s}{d}"));
                }
            });
            ui.horizontal(|ui| {
                let p = b.pick.clone().unwrap_or_default();
                let added = b.order.iter().any(|o| o.0 == p);
                let label = if added { t("Clear") } else { t("» Add »") };
                if ui
                    .add_enabled(b.pick.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    match added {
                        true => b.order.retain(|o| o.0 != p),
                        false => b.order.push((p, b.descending)),
                    }
                }
                if ui.button(t("Add All")).clicked() {
                    b.order = selected.iter().map(|s| (s.clone(), b.descending)).collect();
                }
                if ui.button(t("Clear All")).clicked() {
                    b.order.clear();
                }
                ui.radio_value(&mut b.descending, false, t("Ascending"));
                ui.radio_value(&mut b.descending, true, t("Descending"));
            });
            // 🔸 Décroissant was not written in IO-05's test: ` DESC` here.
            let cols: Vec<String> = b
                .order
                .iter()
                .map(|(c, d)| if *d { format!("{c} DESC") } else { c.clone() })
                .collect();
            insert = Some(oi::order_by(&od.sql, &cols));
        }
    }
    ui.separator();
    ui.label(t(BUILDER_INTRO));
    ui.label(t("SQL Query"));
    ui.add(
        egui::TextEdit::multiline(&mut od.sql)
            .code_editor()
            .desired_rows(6)
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                insert.is_some(),
                egui::Button::new(t("Insert into SQL Query")),
            )
            .clicked()
            && let Some(q) = insert
        {
            od.sql = q;
        }
        if ui.button(t("Clear Query")).clicked() {
            od.sql.clear();
        }
    });
    ok_cancel(ui, t("Execute"), !od.sql.trim().is_empty())
}

fn source_options(ui: &mut egui::Ui, o: egui::Pos2, imp: &mut Import) -> bool {
    use crate::wpf::{self, INK, at};
    use Format::{Csv, Dbf, Merge, Tab, Xml};
    // IO-05 §2.4: shown greyed for an ODBC source.
    let on = !imp.odbc;
    if on && (imp.bytes.is_empty() || !matches!(imp.format, Csv | Tab | Merge | Xml | Dbf)) {
        return false;
    }
    let before = (imp.charset, imp.delimiter);
    wpf::text(
        ui,
        o,
        17.0,
        403.0,
        t("Character set for the source file:"),
        INK,
    );
    let r = wpf::at(o, [233.0, 398.0, 221.0, 25.0]);
    wpf::combo_menu(ui, r, "imp_cs", imp.charset.label(), on, false, |ui| {
        for c in SOURCE_CHARSETS {
            match c {
                Ok(c) => ui.selectable_value(&mut imp.charset, c, c.label()),
                Err(s) => ui.add_enabled(false, egui::Button::selectable(false, t(s))),
            };
        }
    });
    if matches!(imp.format, Csv | Tab) {
        wpf::text(
            ui,
            o,
            17.0,
            433.0,
            t("Field delimiter for the source file:"),
            INK,
        );
        let presets = [
            ('\t', t("Tab")),
            (',', t("Comma")),
            (';', t("Semicolon")),
            (' ', t("Space")),
        ];
        let current = imp
            .delimiter
            .unwrap_or(if imp.format == Tab { '\t' } else { ',' });
        let preset = presets.iter().find(|p| p.0 == current && !imp.other);
        let fr = i18n::french();
        let r = at(o, [17.0, 453.0, 427.0, 60.0]);
        ui.painter()
            .rect_filled(r, 4.0, crate::chrome::rgb(0xE3E3E3));
        let n = if fr {
            "radio Délimiteur prédéfini"
        } else {
            "Preset delimiter"
        };
        let r = at(o, [27.0, 456.0, 416.0, 30.0]);
        if wpf::radio_bare(ui, r, n, preset.is_some(), on) && preset.is_none() {
            imp.delimiter = Some(',');
            imp.other = false;
        }
        let items: Vec<_> = presets
            .iter()
            .map(|&(c, s)| (c, s, Some(&(c, s)) == preset))
            .collect();
        let shown = preset.map_or(presets[1].1, |p| p.1);
        let r = at(o, [46.0, 460.0, 200.0, 21.0]);
        if let Some(c) = wpf::combo(ui, r, "imp_delim", shown, on && preset.is_some(), &items) {
            imp.delimiter = Some(c);
        }
        let n = if fr { "radio Autre" } else { "Other delimiter" };
        let r = at(o, [27.0, 486.0, 411.0, 24.0]);
        // Until its character is typed, the file reads as before.
        let picked = wpf::radio_bare(ui, r, n, preset.is_none(), on) && preset.is_some();
        imp.other |= picked;
        wpf::text(ui, o, 46.0, 490.0, t("Other:"), INK);
        let mut other: String = imp
            .delimiter
            .filter(|_| preset.is_none())
            .map(String::from)
            .unwrap_or_default();
        let n = if fr {
            "Autre délimiteur"
        } else {
            "Other delimiter character"
        };
        let r = at(o, [86.0, 487.0, 100.0, 22.0]);
        let typed = wpf::text_box(ui, r, &mut other, n, on && (preset.is_none() || picked));
        if picked {
            typed.request_focus();
        }
        if typed.changed()
            && let Some(c) = other.chars().last()
        {
            imp.delimiter = Some(c);
        }
    }
    before != (imp.charset, imp.delimiter)
}

/// The ⚙ button beside an option (BaseCraft's own drawing), named
/// « engrenage » (VIS-19 §4).
fn gear(ui: &egui::Ui, r: egui::Rect, on: bool) -> egui::Response {
    // Two of them: their own ids.
    let id = ui.scope_id().with(("gear", r.min.y as i32));
    let sense = if on {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let resp = ui.interact(r, id, sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, "engrenage"));
    let rgb = crate::chrome::rgb;
    let (fill, line, ink) = match on {
        true => (0xDDDDDD, 0x707070, 0x555555),
        false => (0xF4F4F4, 0xADB2B5, 0x838383),
    };
    let line = egui::Stroke::new(1.0, rgb(line));
    let inside = egui::StrokeKind::Inside;
    ui.painter().rect(r, 0.0, rgb(fill), line, inside);
    cog(ui.painter(), r.center(), rgb(ink));
    resp
}

/// Whether a field has an auto-enter option.
fn has_auto_enter(f: &engine::Field) -> bool {
    let d = &f.def;
    f.kind == FieldKind::Normal
        && (d.auto_serial()
            || d.auto_lookup()
            || d.auto_stamp().is_some()
            || d.auto_constant()
            || d.auto_calculation()
            || d.auto_last_visited())
}

fn cog(p: &egui::Painter, c: egui::Pos2, ink: egui::Color32) {
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let v = egui::vec2(a.cos(), a.sin());
        p.line_segment([c + v * 4.0, c + v * 7.5], egui::Stroke::new(2.5, ink));
    }
    p.circle_stroke(c, 4.5, egui::Stroke::new(2.0, ink));
}

#[cfg(test)]
impl App {
    /// What Export would write for the open Export dialog (tests: the
    /// Export button opens a file dialog).
    pub fn export_now(&mut self) -> Option<Vec<u8>> {
        let ex = self.m8.export.take()?;
        self.export_bytes(&ex).map(|x| x.1)
    }

    pub fn close_find(&mut self) {
        if let Some(f) = self.m8.find.as_mut() {
            f.shown = false;
        }
    }

    /// The Find/Replace dialog's texts (tests).
    pub fn find_texts(&self) -> Option<(String, String)> {
        let f = self.m8.find.as_ref()?;
        Some((f.q.find.clone(), f.q.replace.clone()))
    }

    pub fn dialogs_open(&self) -> bool {
        let m = &self.m8;
        m.find.as_ref().is_some_and(|f| f.shown)
            || m.replace.is_some()
            || m.import.is_some()
            || m.folder.is_some()
            || m.xml.is_some()
            || m.odbc.is_some()
            || m.export.is_some()
            || m.excel.is_some()
            || m.omit.is_some()
            || m.confirm.is_some()
    }
}

/// Saves `bytes`: a save dialog on desktop, a download in the browser.
/// False: cancelled, or not written (`error`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_bytes(
    _ctx: &egui::Context,
    name: String,
    ext: &str,
    bytes: Vec<u8>,
    error: &mut Option<String>,
) -> bool {
    let Some(p) = crate::launch::save_file(
        rfd::FileDialog::new()
            .add_filter(ext, &[ext])
            .set_file_name(&name),
    ) else {
        return false;
    };
    let r = std::fs::write(p, bytes);
    let ok = r.is_ok();
    if let Err(e) = r {
        *error = Some(e.to_string());
    }
    ok
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_bytes(
    _ctx: &egui::Context,
    name: String,
    _ext: &str,
    bytes: Vec<u8>,
    _error: &mut Option<String>,
) -> bool {
    wasm_bindgen_futures::spawn_local(async move {
        if let Some(h) = rfd::AsyncFileDialog::new()
            .set_file_name(&name)
            .save_file()
            .await
        {
            let _ = h.write(&bytes).await;
        }
    });
    true
}

/// APP-D2 R7: « Current field » with no active field (905).
fn no_active_field() -> &'static str {
    if i18n::french() {
        "L'option Rechercher et remplacer “Rubrique active” requiert la sélection d'une rubrique."
    } else {
        "The Find/Replace option “Current field” requires a field to be selected."
    }
}

/// APP-D2 R19: what Replace All left alone, `records` in use elsewhere and
/// matches in `fields` that cannot be modified. 🔸 The English text.
fn replace_all_skipped(records: usize, fields: usize) -> String {
    if i18n::french() {
        format!(
            "Certaines rubriques et/ou certains enregistrements n'ont pu être modifiés, car ils étaient utilisés par d'autres personnes, ils n'étaient pas modifiables ou vos autorisations d'accès ne vous permettent pas de les changer.\n\n{records} enregistrements ont été ignorés.\n{fields} rubriques ont été ignorées."
        )
    } else {
        format!(
            "Some fields and/or records could not be changed because they were in use by others, were not modifiable, or your access privileges do not allow you to change them.\n\n{records} records were skipped.\n{fields} fields were skipped."
        )
    }
}

/// APP-12 v1.1 §2.5: the Replace All question, its options line repeating
/// the dialog's choices (search within, across, the layout, the
/// direction). 🔸 Only the defaults and the French text were seen.
fn replace_all_question(st: &FindDialog) -> String {
    let lower = |s: &str| {
        let mut c = s.chars();
        c.next()
            .map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
    };
    let fields = if st.current_field {
        "Current field"
    } else {
        "All fields"
    };
    let records = if st.current_only {
        "Current record"
    } else {
        "All records"
    };
    let dir = match st.dir {
        Direction::Forward => "Forward",
        Direction::Backward => "Backward",
        Direction::All => "All",
    };
    let opts = [fields, records, "current layout", dir]
        .map(|s| lower(t(s)))
        .join(", ");
    let (f, r) = (&st.q.find, &st.q.replace);
    if i18n::french() {
        format!(
            "Souhaitez-vous remplacer définitivement les occurrences de “{f}” par “{r}” ? Options : {opts}"
        )
    } else {
        format!(
            "Do you want to permanently replace all occurrences of “{f}” with “{r}”? Options: {opts}"
        )
    }
}

#[cfg(test)]
mod u02_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journey_tests::J;
    use egui_kittest::kittest::{NodeT, Queryable};
    use std::sync::mpsc;

    fn invoices(app: &App, field: &str) -> Vec<String> {
        rows_of(app, "Invoices", field)
    }

    fn occ_of(app: &App, name: &str) -> Occ {
        let all = &app.doc.as_ref().unwrap().db.occurrences;
        Occ(all.iter().find(|o| o.name == name).unwrap().id)
    }

    fn rows_of(app: &App, table: &str, field: &str) -> Vec<String> {
        let db = &app.doc.as_ref().unwrap().db;
        let t = db.tables.iter().find(|t| t.name == table).unwrap();
        let f = t.field_by_name(field).unwrap().id;
        (0..t.records.len())
            .map(|r| db.value(t.id, r, f).to_text())
            .collect()
    }

    /// FND-05 v1.1 §2.6: Omit Multiple opens with 1; 0 omits nothing,
    /// with no alert; Show Omitted Only with every record found gives an
    /// empty found set, with no alert.
    #[test]
    fn omit_zero_and_show_omitted_of_all() {
        let mut app = crate::ui_tests::shop_app();
        let t = app.table().unwrap();
        app.show_all();
        let all = app.found(app.on(t)).len();
        assert!(all > 0);
        app.ask_omit_multiple();
        assert_eq!(app.m8.omit.as_ref().unwrap().0, "1");
        app.m8.omit = None;
        assert_eq!(app.omit_multiple(0), Ok(()));
        assert_eq!(app.found(app.on(t)).len(), all);
        app.show_omitted();
        assert_eq!(app.found(app.on(t)).len(), 0);
        assert!(app.messages.is_empty() && app.error.is_none());
    }

    /// APP-12 R01–R09 on the Shop file: a calculation `Tag` (ClientName &
    /// "zz") on the Invoices layout after the three fields, two invoices
    /// (Ada, Bob).
    #[test]
    fn find_replace_session() {
        let ctx = egui::Context::default();
        let mut app = crate::ui_tests::shop_app();
        let (t, name, tag) = {
            let d = app.doc.as_mut().unwrap();
            let ti =
                d.db.tables
                    .iter()
                    .position(|t| t.name == "Invoices")
                    .unwrap();
            let t = &mut d.db.tables[ti];
            let name = t.field_by_name("ClientName").unwrap().id;
            let mut c = t.fields[0].clone();
            c.id = 99;
            c.name = "Tag".into();
            c.kind = FieldKind::Calculated;
            c.calc = Some("${ClientName} & \"zz\"".into());
            t.fields.push(c);
            let tid = t.id;
            let cid = t.field_by_name("ClientId").unwrap().id;
            // The calculation is computed when its field changes.
            d.db.set_values(tid, 0, &[(name, "Ada".into())]);
            let r = d.db.new_record(tid).unwrap();
            d.db.set_values(tid, r, &[(cid, "2".into())]);
            let l = &mut d.layouts[app.layout];
            let mut o = l.objects.iter().find(|o| o.id == 102).unwrap().clone();
            o.id = 103;
            o.bounds.left += 130.0;
            o.bounds.right += 130.0;
            o.field = o.field.map(|(to, _, r)| (to, 99, r));
            l.objects.push(o);
            (tid, name, 99)
        };
        assert_eq!(invoices(&app, "ClientName"), ["Ada", "Bob"]);
        app.current.insert(app.on(t), 0);
        assert_eq!(invoices(&app, "Tag"), ["Adazz", "Bobzz"]);
        assert_eq!(
            (app.layout_fields().len(), app.layout_fields()[3]),
            (4, tag)
        );
        // R01: nothing searched yet.
        assert!(!app.find_searched());
        app.open_find_replace();
        let st = app.m8.find.as_mut().unwrap();
        assert_eq!((st.q.find.as_str(), st.dir), ("", Direction::Forward));
        st.q.find = "zz".into();
        let mut st = app.m8.find.take().unwrap();
        app.find_replace_do(&ctx, &mut st, 0);
        app.m8.find = Some(st);
        // APP-12 v1.1 §2.5: Replace All's question, the dialog's options.
        crate::i18n::set_french(Some(true));
        assert_eq!(
            replace_all_question(app.m8.find.as_ref().unwrap()),
            "Souhaitez-vous remplacer définitivement les occurrences de “zz” par “” ? Options : toutes les rubriques, tous les enregistrements, modèle actif, vers l'avant"
        );
        crate::i18n::set_french(None);
        // R02: in the calculation of the first record; R03 enabled.
        let last = |app: &App| app.m8.find.as_ref().unwrap().last.clone().unwrap();
        assert_eq!((last(&app).pos, last(&app).field), (0, tag));
        assert!(app.find_searched());
        // R05: closed and reopened, the texts are kept.
        app.close_find();
        assert!(!app.dialogs_open());
        app.m8.find.as_mut().unwrap().q.match_case = true;
        app.m8.find.as_mut().unwrap().q.whole_word = true;
        app.close_find();
        app.open_find_replace();
        assert_eq!(app.find_texts(), Some(("zz".into(), String::new())));
        // APP-12 v1.2 §2.6: the check boxes are off again.
        let q = &app.m8.find.as_ref().unwrap().q;
        assert!(!q.match_case && !q.whole_word);
        app.close_find();
        // R04: Find Again goes on to the next record.
        app.find_again(&ctx, false);
        assert_eq!((last(&app).pos, app.current[&app.on(t)]), (1, 1));
        // R06: Replace & Find Again in a calculation: the alert, nothing
        // replaced.
        app.find_again(&ctx, true);
        assert!(app.messages.last().unwrap().1.contains("not modifiable"));
        assert_eq!(last(&app).pos, 1);
        // R09: past the last record, the search starts again at the first.
        app.find_again(&ctx, false);
        assert_eq!((last(&app).pos, app.current[&app.on(t)]), (0, 0));
        // Replace & Find Again in a normal field; the match was handed to
        // the field editor to select.
        app.m8.find.as_mut().unwrap().q = FindReplace {
            find: "bob".into(),
            replace: "Rob".into(),
            ..Default::default()
        };
        app.find_again(&ctx, false);
        assert_eq!((last(&app).pos, last(&app).field), (1, name));
        let sel =
            ctx.data(|d| d.get_temp::<(u64, usize, usize, usize)>(crate::objects::select_id()));
        assert_eq!(sel, Some((101, 1, 0, 3)));
        app.find_again(&ctx, true);
        assert_eq!(invoices(&app, "ClientName"), ["Ada", "Rob"]);
        // APP-12 v1.1 §2.5: no match, no alert and no status.
        let mut st = app.m8.find.take().unwrap();
        let q = st.q.clone();
        st.q.find = "qqzzqq".into();
        let n = app.messages.len();
        app.find_replace_do(&ctx, &mut st, 0);
        assert!(st.status.is_empty() && st.last.is_none());
        assert_eq!(app.messages.len(), n);
        st.q = q;
        app.m8.find = Some(st);
        // R07: Find Selected takes the selected text, keeps Replace with.
        let at = |a, b| {
            use egui::text::{CCursor, CCursorRange};
            Some(CCursorRange::two(CCursor::new(a), CCursor::new(b)))
        };
        app.menu_state.field = Some(crate::toolbar::Focus {
            id: egui::Id::NULL.with("f"),
            record: Some((t, 0, name)),
            find: None,
        });
        app.menu_state.selection = at(0, 1);
        app.find_selected();
        assert_eq!(app.find_texts(), Some(("A".into(), "Rob".into())));
        // APP-12 v1.1 §2.5: it opens no window.
        assert!(!app.dialogs_open());
        // R08: Layout mode searches the labels, from the selection on, and
        // the texts are still there.
        app.menu_state.field = None;
        app.enter_layout();
        assert_eq!(app.find_texts(), Some(("A".into(), "Rob".into())));
        let ds = app.designer.as_mut().unwrap();
        for (id, text) in [(300, "kU"), (301, "x"), (302, "kU0")] {
            ds.layout.objects.push(fmp12::layouts::LayoutObject {
                id,
                kind: fmp12::layouts::kind::TEXT,
                text: Some(text.into()),
                ..Default::default()
            });
        }
        app.m8.find.as_mut().unwrap().q.find = "u".into();
        app.find_again(&ctx, false);
        assert_eq!(app.designer.as_ref().unwrap().selection(), [300]);
        app.find_again(&ctx, false);
        assert_eq!(app.designer.as_ref().unwrap().selection(), [302]);
        app.find_again(&ctx, false);
        assert_eq!(app.designer.as_ref().unwrap().selection(), [300]);
    }

    /// The Shop file on its Clients layout, with a table Stock no
    /// relationship leads to.
    fn stock() -> J {
        use fmp12::schema::DataType as T;
        let shop = crate::ui_tests::shop_app();
        let bytes = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let s = db.add_table(&mut file, "Stock").unwrap();
        for (n, ty) in [("Zone", T::Number), ("Article", T::Text), ("Mois", T::Date)] {
            let f = fmp12::schema_edit::FieldSpec::new(n, ty);
            db.add_field(&mut file, s, &f).unwrap();
        }
        let mut app = App::default();
        app.open("Shop".into(), db.save(&file).unwrap());
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Clients").unwrap();
        let mut j = J::new();
        j.h = crate::ui_tests::harness_for(app);
        j.run(3);
        j
    }

    impl J {
        fn source(&mut self, name: &str, bytes: &[u8]) {
            self.h.state_mut().start_import(name.into(), bytes.to_vec());
            self.run(3);
        }

        /// The mapping dialog's target field per source column.
        fn mapped(&self) -> Vec<String> {
            let imp = self.app().m8.import.as_ref().expect("the mapping dialog");
            let fields = self.app().target_fields(imp);
            let name = |t: &Option<u32>| {
                let f = fields.iter().find(|f| Some(f.0) == *t);
                f.map_or("—".to_string(), |f| f.1.clone())
            };
            imp.targets.iter().map(name).collect()
        }

        /// The dialog's Import button, below the arrows of the same name.
        fn import_button(&mut self) {
            let all = self.h.query_all_by_label("Import").map(|n| n.rect());
            let b = all.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
            crate::journey_tests::press(&mut self.h, b.center());
            self.run(4);
        }

        fn choose(&mut self, menu: &str, entry: &str) {
            assert!(self.click(menu), "{menu}");
            assert!(self.click(entry), "{entry}");
        }
    }

    /// The mapping dialog's *Importer* on SCH-03 v1.6 §2.10's rows, columns
    /// ClientId, ClientName (a lookup) and, last, Ref (a replacing
    /// calculation); `skip`: the target of column 2 is set to « Don't
    /// import ». ClientId, ClientName, Size and Ref of the new records.
    fn dialog_import(csv: &str, auto: bool, skip: bool) -> Vec<String> {
        use fmp12::schema::DataType as T;
        let shop = crate::ui_tests::shop_app();
        let mut file =
            fmp12::File::from_bytes(shop.doc.as_ref().unwrap().file.bytes().to_vec()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap().id;
        let mut f = fmp12::schema_edit::FieldSpec::new("Ref", T::Text);
        f.auto_enter.calculation = Some("ClientId & \"|x\"".into());
        f.auto_enter.replace_existing = true;
        db.add_field(&mut file, t, &f).unwrap();
        // Client 3 has no name.
        let c = db.tables.iter().find(|t| t.name == "Clients").unwrap();
        let (ct, id) = (c.id, c.field_by_name("Id").unwrap().id);
        let r = db.new_record(ct).unwrap();
        db.set_values(ct, r, &[(id, "3".into())]);
        let mut app = App::default();
        app.open("Shop".into(), db.save(&file).unwrap());
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
        let had = invoices(&app, "Ref").len();
        let mut j = J::new();
        j.h = crate::ui_tests::harness_for(app);
        j.run(3);
        j.source("in.csv", csv.as_bytes());
        assert_eq!(j.mapped(), ["ClientId", "ClientName", "Size", "Ref"]);
        if skip {
            let row = j.text_rect("ClientName").expect("its row");
            let near = |r: &egui::Rect| (r.center().y - row.center().y).abs() < 8.0;
            let arrows: Vec<_> = (j.h.query_all_by_label("Import"))
                .map(|n| n.rect())
                .collect();
            let at = arrows.into_iter().rfind(near).expect("its arrow").center();
            crate::journey_tests::press(&mut j.h, at);
            j.run(2);
            assert!(j.click("Don't import this field"));
        }
        if !auto {
            assert!(j.click("Perform auto-enter options"));
        }
        j.import_button();
        let cols = ["ClientId", "ClientName", "Size", "Ref"].map(|f| invoices(j.app(), f));
        (had..cols[0].len())
            .map(|r| cols.each_ref().map(|c| c[r].clone()).join(","))
            .collect()
    }

    /// SCH-03 v1.6 §2.10 through the dialog: ticked, a lookup that finds a
    /// name and a replacing calculation win over the values imported;
    /// unticked, these are stored as they are. IO-01 v1.2 §2.6.1: a target
    /// not imported uses up its column.
    #[test]
    fn import_dialog_auto_enter_and_positions() {
        let csv = "1,E1,S,R1\r\n99,E2,S,R2\r\n3,E4,S,R4\r\n";
        assert_eq!(
            dialog_import(csv, true, false),
            ["1,Ada,S,1|x", "99,E2,S,99|x", "3,E4,S,3|x"]
        );
        assert_eq!(
            dialog_import(csv, false, false),
            ["1,E1,S,R1", "99,E2,S,R2", "3,E4,S,R4"]
        );
        assert_eq!(
            dialog_import(csv, true, true),
            ["1,Ada,S,1|x", "99,,S,99|x", "3,,S,3|x"]
        );
        assert_eq!(
            dialog_import(csv, false, true),
            ["1,,S,R1", "99,,S,R2", "3,,S,R4"]
        );
    }

    /// IO-04 v1.1 §2.1a: the menus' entries, in order, in French; what
    /// cannot be picked is greyed.
    #[test]
    fn import_menus() {
        let mut j = stock();
        i18n::set_french(Some(true));
        // An occurrence of another file's table.
        let db = &mut j.h.state_mut().doc.as_mut().unwrap().db;
        let mut o = db.occurrences[0].clone();
        (o.id, o.name) = (900, "Ailleurs".into());
        o.base_table = 0x8001_0081;
        assert!(fmp12::graph::external_source(o.base_table).is_some());
        db.occurrences.push(o);
        j.source("imp.csv", "Nom;Valeur\r\nA;1\r\n".as_bytes());
        // Opens the drop-down showing `value`; its entries, top to bottom,
        // and whether they can be picked.
        let listed = |j: &mut J, value: &str, want: &[(&str, bool)]| {
            let role = egui::accesskit::Role::ComboBox;
            let all = j.h.query_all_by_role(role);
            let shows = |n: &egui_kittest::Node<'_>| {
                let a = n.accesskit_node();
                a.value().as_deref() == Some(value) || a.label().as_deref() == Some(value)
            };
            all.into_iter().find(shows).expect(value).click();
            j.run(3);
            let mut above = f32::MIN;
            for (s, on) in want {
                let n = j.h.query_all_by_label(s).next_back().expect(s);
                assert_eq!(!n.accesskit_node().is_disabled(), *on, "{s}");
                assert!(n.rect().top() > above, "{s} is not below the one before");
                above = n.rect().top();
            }
            j.h.key_press(egui::Key::Escape);
            j.run(3);
            assert!(j.app().m8.import.is_some(), "Escape closed the dialog");
        };
        listed(
            &mut j,
            "Table active (“Clients”)",
            &[
                ("Table active (“Clients”)", true),
                ("Tables liées", false),
                ("Invoices", true),
                ("Tables non liées", false),
                ("Ailleurs", false),
                ("Stock", true),
                ("Nouvelle table (\"imp\")", true),
                ("Gérer la base de données...", true),
            ],
        );
        listed(
            &mut j,
            "liste Données",
            &[
                ("Utiliser comme noms de rubriques", true),
                ("Données", true),
                ("Exclu", true),
            ],
        );
        listed(
            &mut j,
            "liste Ordre précédent",
            &[
                ("Noms correspondants", true),
                ("Ordre précédent", true),
                ("Ordre de création", true),
                ("Nom", true),
                ("Type de rubrique", true),
                ("Tri perso.", true),
            ],
        );
        listed(
            &mut j,
            "Unicode (UTF-8)",
            &[
                ("Windows (ANSI)", true),
                ("ASCII (DOS)", true),
                ("Macintosh", true),
                ("Unicode (UTF-16)", true),
                ("Unicode (UTF-16, Macintosh)", true),
                ("Unicode (UTF-8)", true),
                ("Japonais (Maj-JIS)", false),
                ("Chinois simplifié (GB)", false),
                ("Chinois traditionnel (Big-5)", false),
                ("Coréen (EUC-KR)", false),
            ],
        );
        listed(
            &mut j,
            "Virgule",
            &[
                ("Tabulation", true),
                ("Virgule", true),
                ("Point-virgule", true),
                ("Espace", true),
            ],
        );
        // No related occurrence.
        let app = j.h.state_mut();
        app.doc.as_mut().unwrap().db.relationships.clear();
        j.run(2);
        listed(
            &mut j,
            "Table active (“Clients”)",
            &[
                ("Tables liées", false),
                ("<Aucune>", false),
                ("Invoices", true),
            ],
        );
        // The open dialog's types; .xls is not one, and is refused.
        let types: Vec<_> = IMPORT_TYPES.iter().map(|x| (x.0, x.2.join(" "))).collect();
        assert_eq!(types[0], ("Tout format", "*".into()));
        assert_eq!(types[2].1, "tab txt");
        j.h.state_mut().m8.import = None;
        j.source("old.xls", b"\xD0\xCF\x11\xE0");
        assert!(j.app().m8.import.is_none());
        assert_eq!(j.app().messages.last().unwrap().1, t(NO_XLS));
        i18n::set_french(None);
    }

    /// An import into a related table lands there, with its auto-enter
    /// options; the layout shown, its table and found set stay.
    #[test]
    fn import_into_a_related_table() {
        let mut j = stock();
        let clients = rows_of(j.app(), "Clients", "Name");
        let (layout, to) = (j.app().layout, j.app().occ().unwrap());
        let of = occ_of(j.app(), "Invoices");
        // The record open is committed first.
        let t = j.app().table().unwrap();
        j.h.state_mut().editing = Some((t, 0));
        j.source("new.csv", b"ClientId,Size\r\n2,S\r\n1,L\r\n");
        j.choose("Data list", "Use as field names");
        assert_eq!(j.mapped(), ["—", "—"], "no such fields in Clients");
        assert!(j.pick("Current Table (“Clients”)", "Invoices"));
        assert_eq!(j.mapped(), ["ClientId", "Size"]);
        j.import_button();
        assert!(j.click("OK"), "the summary");
        assert_eq!(invoices(j.app(), "Size"), ["M", "S", "L"]);
        assert_eq!(invoices(j.app(), "ClientName")[1..], ["Bob", "Ada"]);
        assert_eq!(rows_of(j.app(), "Clients", "Name"), clients);
        assert_eq!((j.app().layout, j.app().editing), (layout, None));
        // The target's found set is the records imported.
        let a = j.h.state_mut();
        assert_eq!(a.found(of), &[1, 2]);
        assert_eq!(a.found(to), &[0, 1]);
        // Update asks for a match field; the dialog stays.
        j.source("upd.csv", b"ClientId,Size\r\n2,XL\r\n");
        j.choose("Data list", "Use as field names");
        assert!(j.pick("Current Table (“Clients”)", "Invoices"));
        assert!(j.press_label("Add"));
        assert!(j.click("Update"));
        j.import_button();
        assert_eq!(j.app().messages.last().unwrap().1, NO_MATCH_FIELD);
        assert!(j.click("OK"));
        let arrow = j.h.query_all_by_label("Import").map(|n| n.rect());
        let arrow = arrow.min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        crate::journey_tests::press(&mut j.h, arrow.center());
        j.run(2);
        assert!(j.click("Match records based on this field"));
        j.import_button();
        assert!(j.click("OK"), "the summary");
        assert_eq!(invoices(j.app(), "Size"), ["M", "XL", "L"]);
        j.finish();
    }

    /// The record open does not validate: its alert is answered over the
    /// dialog, which stays; nothing is imported meanwhile.
    #[test]
    fn import_waits_for_a_valid_record() {
        let mut j = J::new();
        j.h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        let app = j.h.state_mut();
        let t = app.table().unwrap();
        let db = &mut app.doc.as_mut().unwrap().db;
        let size = db.table(t).unwrap().field_by_name("Size").unwrap().id;
        db.set_values(t, 0, &[(size, "Q".into())]);
        app.editing = Some((t, 0));
        j.source(
            "a.csv", b"1
",
        );
        j.import_button();
        assert!(j.app().alert.is_some() && j.app().m8.import.is_some());
        assert_eq!(invoices(j.app(), "Size"), ["Q"]);
        assert!(j.click("OK") || j.click("Yes"), "the alert's button");
        assert!(j.app().alert.is_none() && j.app().m8.import.is_some());
        j.finish();
    }

    /// The target arrangements, the user's own, and the last import's
    /// the next time.
    #[test]
    fn import_arrangements() {
        let mut j = stock();
        let csv = b"1,2,3\r\n";
        j.source("a.csv", csv);
        assert!(j.pick("Current Table (“Clients”)", "Stock"));
        // No import yet: the creation order.
        assert_eq!(j.mapped(), ["Zone", "Article", "Mois"]);
        for (order, want) in [
            ("Name", ["Article", "Mois", "Zone"]),
            ("Field type", ["Article", "Zone", "Mois"]),
            ("Matching names", ["—", "—", "—"]),
            ("Creation order", ["Zone", "Article", "Mois"]),
        ] {
            j.choose("Arrange by list", order);
            assert_eq!(j.mapped(), want, "{order}");
        }
        // The first column by hand: Custom, which changes nothing.
        assert!(j.press_label("Zone"));
        assert!(j.click("—"));
        assert_eq!(j.mapped(), ["—", "Article", "Mois"]);
        assert_eq!(j.app().m8.import.as_ref().unwrap().order, Arrange::Custom);
        j.choose("Arrange by list", "Custom order");
        assert_eq!(j.mapped(), ["—", "Article", "Mois"]);
        j.import_button();
        assert!(j.click("OK"), "the summary");
        assert_eq!(rows_of(j.app(), "Stock", "Article"), ["2"]);
        // The last order, of that table only.
        j.source("b.csv", csv);
        assert_eq!(j.mapped(), ["Id", "Name", "—"]);
        assert!(j.pick("Current Table (“Clients”)", "Stock"));
        assert_eq!(j.mapped(), ["—", "Article", "Mois"]);
        j.finish();
    }

    /// The shop file on its Invoices layout.
    fn shop() -> J {
        let mut j = J::new();
        j.h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        j.run(3);
        j
    }

    /// REC-07: Replace Field Contents with a formula that does not compile
    /// replaces nothing, and the dialog stays; the names of the functions
    /// are read in French as in every formula.
    #[test]
    fn replace_checks_its_formula() {
        let mut j = shop();
        calc::functions::set_use_system_formats(true);
        let field = {
            let d = j.app().doc.as_ref().unwrap();
            let t = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
            t.field_by_name("Size").unwrap().id
        };
        for (calc, ok) in [
            ("Upper ( Size", false),
            ("", false),
            ("Nothing ( Size )", false),
            // LOC-01 §2.4.1: the system's decimal separator is `,`.
            ("Size & 1.5", false),
            ("Majuscule ( \"xl\" ) & Size", true),
        ] {
            j.h.state_mut().open_replace_contents();
            let st = j.h.state_mut().m8.replace.as_mut().unwrap();
            let to = st.field.unwrap().0;
            (st.field, st.kind, st.calc) = (Some((to, field)), 2, calc.into());
            j.run(3);
            assert!(j.click("Replace"));
            j.run(3);
            let want = if ok { "XLM" } else { "M" };
            assert_eq!(invoices(j.app(), "Size"), [want], "{calc:?}");
            assert_eq!(j.app().m8.replace.is_none(), ok, "{calc:?}");
            assert_eq!(j.app().messages.is_empty(), ok, "{calc:?}");
            let app = j.h.state_mut();
            app.messages.clear();
            app.m8.replace = None;
        }
        calc::functions::set_use_system_formats(false);
        j.finish();
    }

    /// Replace acts on the match shown, never on the record the window has
    /// moved to since.
    #[test]
    fn replace_after_another_record_was_shown() {
        let ctx = egui::Context::default();
        let mut app = crate::ui_tests::shop_app();
        let (o, t) = (app.occ().unwrap(), app.table().unwrap());
        let size = {
            let db = &mut app.doc.as_mut().unwrap().db;
            let size = db.table(t).unwrap().field_by_name("Size").unwrap().id;
            let r = db.new_record(t).unwrap();
            db.set_values(t, r, &[(size, "M".into())]);
            size
        };
        app.found.insert(o, vec![0, 1]);
        app.current.insert(o, 0);
        app.open_find_replace();
        let mut st = app.m8.find.take().unwrap();
        (st.q.find, st.q.replace) = ("M".into(), "L".into());
        app.find_replace_do(&ctx, &mut st, 0);
        assert_eq!(st.last.as_ref().map(|h| (h.pos, h.field)), Some((0, size)));
        // The next record, then the same one in another order.
        app.current.insert(o, 1);
        app.find_replace_do(&ctx, &mut st, 2);
        assert_eq!(invoices(&app, "Size"), ["M", "M"]);
        app.current.insert(o, 0);
        app.find_replace_do(&ctx, &mut st, 0);
        app.found.insert(o, vec![1, 0]);
        app.current.insert(o, 1);
        app.find_replace_do(&ctx, &mut st, 2);
        assert_eq!(invoices(&app, "Size"), ["L", "M"]);
    }

    /// Export's left list: the layout's fields, those of its table, and
    /// every related occurrence, two relationships away too (FND-04 §2.1).
    #[test]
    fn export_lists_the_table_and_far_occurrences() {
        let mut j = stock();
        {
            let app = j.h.state_mut();
            let at = app.layout;
            let d = app.doc.as_mut().unwrap();
            let id = |db: &engine::Database, n: &str| {
                db.occurrences.iter().find(|o| o.name == n).unwrap().id
            };
            let (left, right) = (id(&d.db, "Invoices"), id(&d.db, "Stock"));
            d.db.relationships.push(fmp12::graph::Relationship {
                left,
                right,
                predicates: vec![fmp12::graph::Predicate {
                    op: fmp12::graph::JoinOp::Equal,
                    left_field: d.db.table_of(left).unwrap().fields[0].id,
                    right_field: d.db.table_of(right).unwrap().fields[0].id,
                }],
                ..Default::default()
            });
            // Only Name stays on the layout.
            let clients = d.db.tables.iter().find(|t| t.name == "Clients").unwrap();
            let name = u64::from(clients.field_by_name("Name").unwrap().id);
            let to = d.layouts[at].table_occurrence;
            d.layouts[at].objects = vec![fmp12::layouts::LayoutObject {
                id: 100,
                kind: 1,
                field: Some((to, name, 1)),
                ..Default::default()
            }];
            app.open_export();
        }
        j.run(3);
        assert!(j.click("Move All"));
        let fields = |j: &J| j.app().m8.export.as_ref().unwrap().fields.len();
        assert_eq!(fields(&j), 1, "the layout's");
        let layout = j.app().doc.as_ref().unwrap().layouts[j.app().layout]
            .name
            .clone();
        let layout = format!("Current Layout (“  {layout} ”)");
        assert!(j.pick(&layout, "Current Table (“  Clients ”)"));
        assert!(j.click("Move All"));
        let table = j.app().doc.as_ref().unwrap().db.tables[0].fields.len();
        assert_eq!(fields(&j), table, "the table's");
        assert!(j.pick("Current Table (“  Clients ”)", "Stock"));
        assert!(j.click("Move All"));
        assert_eq!(fields(&j), table + 3, "Stock's");
        // A layout without a field: the table's.
        let app = j.h.state_mut();
        let at = app.layout;
        app.doc.as_mut().unwrap().layouts[at].objects.clear();
        app.open_export();
        j.run(3);
        assert!(j.click("Move All"));
        assert_eq!(fields(&j), table, "an empty layout");
        j.finish();
    }

    /// The export's summaries are those of the window's sort (FND-06 §2.4),
    /// and its character set opens on Windows (ANSI) (IO-01 §2.1).
    #[test]
    fn export_keeps_the_sort_and_opens_in_ansi() {
        use fmp12::schema_edit::{FieldSpec, FieldType};
        let shop = crate::ui_tests::shop_app();
        let bytes = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        let (tid, cid) = (t.id, t.field_by_name("ClientId").unwrap().id);
        let size = t.field_by_name("Size").unwrap().id;
        let mut run = FieldSpec::summary("Run", fmp12::schema::SummaryOp::Total, cid);
        if let FieldType::Summary { running, by, .. } = &mut run.field_type {
            (*running, *by) = (true, Some(size));
        }
        let run = db.add_field(&mut file, tid, &run).unwrap();
        for (c, s) in [("5", "M"), ("7", "é")] {
            let r = db.new_record(tid).unwrap();
            db.set_values(tid, r, &[(cid, c.into()), (size, s.into())]);
        }
        let mut app = App::default();
        app.open("Shop".into(), db.save(&file).unwrap());
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
        let o = app.occ().unwrap();
        for (sorted, want) in [
            (
                true,
                &b"\"M\",\"1\"\r\n\"M\",\"6\"\r\n\"\xE9\",\"7\"\r\n"[..],
            ),
            (false, b"\"M\",\"1\"\r\n\"M\",\"6\"\r\n\"\xE9\",\"13\"\r\n"),
        ] {
            app.last_sort
                .insert(o, vec![(size, engine::Order::Ascending)]);
            app.sorted.insert(o, sorted);
            app.open_export();
            let ex = app.m8.export.as_mut().unwrap();
            ex.fields = vec![(o.0, size, None), (o.0, run, None)];
            let out = app.export_now().unwrap();
            assert_eq!(out, want, "{sorted} {}", String::from_utf8_lossy(&out));
            assert!(app.messages.is_empty());
        }
        // A letter Windows (ANSI) lacks: said, not lost without a word.
        let r = app.found(o)[0];
        let d = app.doc.as_mut().unwrap();
        d.db.set_values(tid, r, &[(size, "Ł".into())]);
        for (charset, said) in [(Charset::WindowsAnsi, 1), (Charset::Utf8, 0)] {
            app.messages.clear();
            app.open_export();
            let ex = app.m8.export.as_mut().unwrap();
            (ex.fields, ex.charset) = (vec![(o.0, size, None)], charset);
            let out = app.export_now().unwrap();
            assert_eq!(out.contains(&b'?'), said == 1);
            assert_eq!(app.messages.len(), said);
        }
        // Grouped, a summary field comes with « by Size » (IOX-D1 R8).
        app.sorted.insert(o, true);
        crate::i18n::set_french(Some(false));
        app.open_export();
        let ex = app.m8.export.as_mut().unwrap();
        // Run is not on the layout: the table's fields.
        (ex.group, ex.browse) = (vec![true], o.0);
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(3);
        h.get_by_label(crate::browse::t("Move All")).click();
        h.run_steps(3);
        let fields = &h.state().m8.export.as_ref().unwrap().fields;
        let at = |by| fields.iter().position(|f| *f == (o.0, run, by)).unwrap();
        assert_eq!(at(Some(size)) + 1, at(None));
    }

    /// IO-04 §2.1: the preview counts records, not the field names; a
    /// table just chosen shows its first one.
    #[test]
    fn import_preview_counts_records() {
        let mut j = shop();
        let shop = j.app().doc.as_ref().unwrap().file.bytes().to_vec();
        j.source("Old.fmp12", &shop);
        // Clients: 1 Ada, 2 Bob.
        assert!(j.text_rect("1 of 2").is_some(), "Clients");
        assert!(j.text_rect("Ada").is_some(), "the first record's values");
        assert!(j.click("Next record"));
        assert!(j.text_rect("2 of 2").is_some() && j.text_rect("Bob").is_some());
        assert!(j.pick("Clients", "Invoices"));
        assert!(j.text_rect("1 of 1").is_some(), "Invoices");
        // Its names as data: one more record.
        j.choose("Data list", "Data");
        assert!(j.text_rect("1 of 2").is_some(), "names as data");
        // A file's own first row as the names is counted, not shown.
        j.source(
            "a.csv",
            b"Id,Name
7,Eve
8,Zed
",
        );
        assert!(j.text_rect("1 of 3").is_some());
        j.choose("Data list", "Use as field names");
        assert!(j.text_rect("2 of 3").is_some() && j.text_rect("Eve").is_some());
        j.finish();
    }

    /// IO-04 §2.1a: the gear lists the fields that enter themselves; one
    /// unticked takes the source's value. The repeating-fields menu is
    /// greyed when no target field repeats.
    #[test]
    fn import_gear_leaves_a_field_out() {
        let mut j = shop();
        j.source("in.tab", b"1\tE1\tS\r\n");
        let keep = "Keep values in the original record";
        let role = egui::accesskit::Role::ComboBox;
        let menu = |j: &J| {
            let mut all = j.h.query_all_by_role(role);
            let n = all.find(|n| n.accesskit_node().value().as_deref() == Some(keep));
            n.unwrap().accesskit_node().is_disabled()
        };
        assert!(menu(&j), "no field repeats");
        let gear = {
            let all = j.h.query_all_by_label("engrenage");
            all.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
                .unwrap()
                .rect()
                .center()
        };
        crate::journey_tests::press(&mut j.h, gear);
        j.run(3);
        let boxes: Vec<_> = (j.h)
            .query_all_by_role(egui::accesskit::Role::CheckBox)
            .filter(|n| n.accesskit_node().label().as_deref() == Some("ClientName"))
            .map(|n| n.rect().center())
            .collect();
        assert_eq!(boxes.len(), 1);
        crate::journey_tests::press(&mut j.h, boxes[0]);
        j.run(2);
        j.h.key_press(egui::Key::Escape);
        j.run(3);
        j.import_button();
        assert_eq!(invoices(j.app(), "ClientName"), ["Ada", "E1"]);
        j.finish();
    }

    /// The menu of repeating fields, for a CSV file into one that repeats.
    #[test]
    fn import_into_a_repeating_field() {
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("Rep").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let mut f = fmp12::schema_edit::FieldSpec::new("Many", fmp12::schema::DataType::Text);
        f.storage.repetitions = 3;
        db.add_field(&mut file, t, &f).unwrap();
        let mut app = App::default();
        app.open("Rep".into(), db.save(&file).unwrap());
        let mut j = J::new();
        j.h = crate::ui_tests::harness_for(app);
        j.run(3);
        j.source("in.csv", b"a\x1Db\r\n");
        assert!(j.pick(
            "Keep values in the original record",
            "Split values into separate records"
        ));
        j.import_button();
        assert_eq!(rows_of(j.app(), "Rep", "Many"), ["a", "b"]);
        j.finish();
    }

    /// VIS-71 §4: XML Data Source… opens on *HTTP request*.
    #[test]
    fn xml_source_opens_on_http() {
        let mut app = crate::ui_tests::shop_app();
        for (stored, http) in [
            (None, true),
            (Some(("file:a.xml".to_string(), None)), false),
            (Some(("http://127.0.0.1/a.xml".to_string(), None)), true),
        ] {
            app.open_xml_import(stored);
            assert_eq!(app.m8.xml.take().unwrap().xml_http, http);
        }
    }

    /// The first record excluded, a Macintosh file and a delimiter typed.
    #[test]
    fn import_excluded_charset_delimiter() {
        let mut j = stock();
        j.source("m.csv", b"Titre|x\r\n7|Caf\x8E\r\n");
        assert!(j.pick("Current Table (“Clients”)", "Stock"));
        // Not UTF-8: Windows ANSI until told otherwise.
        assert!(j.pick("Windows (ANSI)", "Macintosh"));
        // *Other* chosen: the box takes the keyboard.
        assert!(j.click("Other delimiter"));
        j.run(2);
        assert!(j.app().m8.import.as_ref().unwrap().other);
        assert!(j.h.ctx.memory(|m| m.focused()).is_some());
        assert!(j.type_into("Other delimiter character", "|"));
        assert_eq!(j.mapped(), ["Zone", "Article"]);
        j.choose("Data list", "Excluded");
        j.import_button();
        assert!(j.click("OK"), "the summary");
        assert_eq!(rows_of(j.app(), "Stock", "Article"), ["Café"]);
        assert_eq!(rows_of(j.app(), "Stock", "Zone"), ["7"]);
        j.finish();
    }

    /// Manage Database… from the target menu: the import waits behind it
    /// and takes the field added.
    #[test]
    fn import_waits_for_manage_database() {
        let mut j = stock();
        j.source("a.csv", b"5,Eve,x\r\n");
        // Not imported, whatever happens to the schema.
        j.h.state_mut().m8.import.as_mut().unwrap().arrows[0] = Arrow::Skip;
        assert_eq!(j.mapped(), ["Id", "Name", "—"]);
        assert!(j.pick("Current Table (“Clients”)", "Manage Database..."));
        assert!(j.app().manage_db.is_some() && j.app().m8.import.is_some());
        assert!(j.click("Fields"));
        assert!(j.type_into("Name:", "Extra"));
        assert!(j.click("Create"));
        assert!(j.click("OK"));
        j.run(3);
        assert!(j.app().manage_db.is_none());
        assert_eq!(j.mapped(), ["Id", "Name", "Extra"]);
        j.import_button();
        assert!(j.click("OK"), "the summary");
        assert_eq!(rows_of(j.app(), "Clients", "Extra")[2], "x");
        assert_eq!(rows_of(j.app(), "Clients", "Id")[2], "");
        j.finish();
    }

    /// An Excel file of several sheets: the first one's rows, and a menu
    /// of the others under the file's name.
    #[test]
    fn another_sheet_of_an_excel_file() {
        let sheet = |a: &str| {
            format!(r#"<worksheet><row r="1"><c t="str"><v>{a}</v></c></row></worksheet>"#)
        };
        let (a, b) = (sheet("1"), sheet("2,5"));
        // The third sheet's part is not there.
        let parts = [
            (
                "[Content_Types].xml",
                r#"<Types><Override PartName="/xl/workbook.xml" ContentType="a.sheet.main+xml"/></Types>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Janvier" r:id="r1"/><sheet name="Mars" r:id="r2"/><sheet name="Avril" r:id="r3"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<R><Relationship Id="r1" Target="a.xml"/><Relationship Id="r2" Target="b.xml"/></R>"#,
            ),
            ("xl/a.xml", &a),
            ("xl/b.xml", &b),
        ];
        let parts = parts.map(|(n, x)| (n, x.as_bytes().to_vec()));
        let mut j = stock();
        j.source("Ventes.xlsx", &fmstore::xlsx::zip(&parts, (0, 0)));
        assert_eq!(j.app().m8.import.as_ref().unwrap().rows, [["1"]]);
        assert!(j.pick("Janvier", "Mars"));
        assert_eq!(j.app().m8.import.as_ref().unwrap().rows, [["2,5"]]);
        // One that cannot be read: told, and the menu names the sheet whose
        // rows are there.
        assert!(j.pick("Mars", "Avril"));
        assert!(j.h.state_mut().error.take().is_some());
        let imp = j.app().m8.import.as_ref().unwrap();
        assert_eq!(imp.sheets[imp.sheet], "Mars");
        assert_eq!(imp.rows, [["2,5"]]);
        j.run(2);
        j.import_button();
        assert!(j.click("OK"), "the summary");
        // Two and a half: read in the file's (French) formats.
        assert_eq!(rows_of(j.app(), "Clients", "Id")[2], "2.5");
        j.finish();
    }

    /// Claris help: importing from a FileMaker file needs « Allow
    /// exporting » in that file: refused, no dialog.
    #[test]
    fn import_from_a_file_that_forbids_exporting() {
        use fmp12::security::{Account, Security, flag, save};
        let blank = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
        let f = fmp12::File::from_bytes(blank).unwrap();
        for export in [true, false] {
            let mut sec = Security::load(&f).unwrap();
            let admin = sec.login("Admin", "").unwrap();
            let mut set = sec.sets[2].clone();
            set.name = "Limited".into();
            set.set_flag(flag::EXPORT, export);
            let id = sec.add_set(set);
            // The file logs in as Admin by itself: now a limited account.
            for a in sec.accounts.iter_mut().filter(|a| a.name == "Admin") {
                a.privilege_set = id;
            }
            sec.add_account(Account::new("Boss", "test123", 1));
            let bytes = save(&f, &admin, &sec).unwrap();
            let mut app = crate::ui_tests::shop_app();
            app.start_import("src.fmp12".into(), bytes);
            assert_eq!(app.m8.import.is_some(), export);
            let said = app
                .messages
                .iter()
                .any(|m| m.1 == crate::security_ui::denied());
            assert_eq!(said, !export);
        }
    }

    /// CAL-30 §2.3: the Export and Import dialogs a full-access script
    /// opens work with [Full Access], those of the menu with the account's
    /// set.
    #[test]
    fn dialogs_of_a_full_access_script() {
        use fmp12::security::{RecordAccess, Security, flag};
        for full in [false, true] {
            let mut app = crate::ui_tests::shop_app();
            let blank = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
            let mut sec = Security::load(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
            let mut set = sec.sets[2].clone();
            set.set_flag(flag::EXPORT, true);
            set.records = Some(RecordAccess::NONE);
            let id = sec.add_set(set);
            sec.add_account(fmp12::security::Account::new("v", "test123", id));
            app.doc.as_mut().unwrap().db.access = engine::Access {
                session: Some(sec.login("v", "test123").unwrap()),
                ..Default::default()
            };
            app.elevated(full, |a| a.open_export());
            let ex = app.m8.export.as_mut().unwrap();
            let db = &app.doc.as_ref().unwrap().db;
            let f = db.table_of(ex.to).unwrap().field_by_name("ClientName");
            ex.fields = vec![(ex.to, f.unwrap().id, None)];
            let out = String::from_utf8(app.export_now().unwrap()).unwrap();
            assert_eq!(out.contains("Ada"), full, "{out}");
            let had = invoices(&app, "Size").len();
            app.elevated(full, |a| {
                a.start_import("i.csv".into(), b"Size\nXL\n".to_vec())
            });
            let mut imp = app.m8.import.take().unwrap();
            imp.first = FirstRecord::Names;
            app.arrange(&mut imp, Arrange::Matching);
            app.run_import(&imp);
            assert_eq!(invoices(&app, "Size").len(), had + usize::from(full));
            // Into another table: its own privileges.
            let had = rows_of(&app, "Clients", "Name").len();
            imp.to = Some(occ_of(&app, "Clients"));
            imp.rows[0] = vec!["Name".into()];
            app.arrange(&mut imp, Arrange::Matching);
            app.run_import(&imp);
            let now = rows_of(&app, "Clients", "Name").len();
            assert_eq!(now, had + usize::from(full));
            assert!(!app.is_elevated());
        }
    }

    /// IO-03 v1.2 through the app: Export Records as FMPXMLRESULT, then
    /// File › Import › that file (fmstore's reader), mapped by name; a
    /// FMPDSORESULT file is refused with the 717 alert.
    #[test]
    fn xml_import_round_trip() {
        let mut app = crate::ui_tests::shop_app();
        app.open_export();
        let mut ex = app.m8.export.take().unwrap();
        let fields: Vec<_> = {
            let db = &app.doc.as_ref().unwrap().db;
            let t = db.table_of(ex.to).unwrap();
            ["ClientId", "Size"]
                .iter()
                .map(|n| (ex.to, t.field_by_name(n).unwrap().id, None))
                .collect()
        };
        ex.fields = fields;
        ex.format = Format::Xml;
        let (_, xml) = app.export_bytes(&ex).unwrap();
        assert!(xml.starts_with(b"<?xml"));
        app.start_import("back.xml".into(), xml);
        let imp = app.m8.import.take().expect("mapping dialog");
        assert_eq!(imp.rows[0], ["ClientId", "Size"]);
        app.run_import(&imp);
        assert_eq!(invoices(&app, "Size"), ["M", "M"]);
        assert_eq!(invoices(&app, "ClientName"), ["Ada", "Ada"]);

        app.start_import(
            "d1.xml".into(),
            b"<FMPDSORESULT><ROW/></FMPDSORESULT>".to_vec(),
        );
        assert!(app.m8.import.is_none());
        assert_eq!(
            app.error.as_deref(),
            Some(fmstore::xmlimport::GRAMMAR_ALERT)
        );
        app.start_import("bad.xml".into(), b"<FMPXMLRESULT>".to_vec());
        assert!(
            app.error
                .as_deref()
                .unwrap()
                .starts_with("Erreur d'analyse XML")
        );
    }

    /// Another FileMaker file's container fields come with their files; the
    /// summary names those whose files are kept outside the source.
    #[test]
    fn fmp12_import_brings_containers() {
        use fmp12::schema::DataType;
        use fmp12::schema_edit::{FieldSpec, new_file};
        let mut app = crate::ui_tests::shop_app();
        i18n::set_french(Some(true));
        let mut file = fmp12::File::from_bytes(new_file("Old").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let photo = FieldSpec::new("Photo", DataType::Container);
        let photo = db.add_field(&mut file, t, &photo).unwrap();
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, photo, 1, "a.txt", b"first".to_vec());
        let old = db.save(&file).unwrap();
        let sec = include_bytes!("../../fmp12/tests/fixtures/secure/plain/sec.fmp12").to_vec();
        for (name, bytes, outside) in [("old.fmp12", old, false), ("sec.fmp12", sec, true)] {
            app.start_import(name.into(), bytes);
            let mut imp = app.m8.import.take().expect("mapping dialog");
            imp.new_table = true;
            app.arrange(&mut imp, Arrange::Creation);
            app.run_import(&imp);
            let (_, msg) = app.messages.pop().expect("the summary");
            assert_eq!(msg.contains("Fichiers conteneurs"), outside, "{msg}");
        }
        let db = &app.doc.as_ref().unwrap().db;
        let t = db.tables.iter().find(|t| t.name == "Old").unwrap();
        match db.value(t.id, 0, t.field_by_name("Photo").unwrap().id) {
            calc::Value::Container(c) => {
                assert_eq!((c.name, c.data), ("a.txt".into(), b"first".to_vec()))
            }
            v => panic!("{v:?}"),
        }
    }

    /// IO-06 through the app: a folder (in memory) of two pictures and a
    /// text file, imported by reference: one record per picture, source
    /// field n on field n, then the 700 alert.
    #[test]
    fn folder_import() {
        let mut app = crate::ui_tests::shop_app();
        i18n::set_french(Some(true));
        let mut fs = fmstore::runtime::MemFs::default();
        for p in ["/imp/b.png", "/imp/a.png", "/imp/notes.txt"] {
            fs.files.insert(p.into(), b"\x89PNG\r\n\x1a\n".to_vec());
        }
        let o = fmstore::textio::FolderOptions::default();
        app.start_folder_import(&fs, std::path::Path::new("/imp"), o);
        let mut imp = app.m8.import.take().expect("mapping dialog");
        assert_eq!(imp.rows[0], fmstore::folderimport::PICTURE_SOURCES);
        assert_eq!(imp.rows[1][0], "image:/imp/a.png");
        // Image → ClientName, Nom du fichier → Size; the rest skipped.
        let fields = app.importable(app.occ());
        let id = |n: &str| fields.iter().find(|f| f.1 == n).map(|f| f.0);
        imp.targets = vec![id("ClientName"), id("Size"), None, None];
        imp.arrows = vec![Arrow::Import, Arrow::Import, Arrow::Skip, Arrow::Skip];
        imp.auto_enter = false;
        app.run_import(&imp);
        assert_eq!(invoices(&app, "Size")[1..], ["a.png", "b.png"]);
        assert_eq!(invoices(&app, "ClientName")[1], "image:/imp/a.png");
        let last = app.messages.last().unwrap();
        assert_eq!(last.1, fmstore::folderimport::skipped_alert(1, "imp"));
        // Text files in a folder of pictures: 708.
        let text = fmstore::textio::FolderOptions {
            pictures: false,
            ..o
        };
        fs.files.remove(std::path::Path::new("/imp/notes.txt"));
        app.start_folder_import(&fs, std::path::Path::new("/imp"), text);
        assert!(app.m8.import.is_none());
        let last = app.messages.last().unwrap();
        assert_eq!(last.1, fmstore::folderimport::NONE_FOUND_ALERT);
    }

    /// A worker job: pending until it ends, then its result; a job that
    /// dies reports an error; an abandoned job finishes unseen.
    #[test]
    fn running_job_states() {
        let wait_for = |run: &Running<Vec<Vec<String>>>| loop {
            if let Some(r) = run.poll() {
                break r;
            }
            std::thread::yield_now();
        };
        let (go, wait) = mpsc::channel::<()>();
        let run = Running::start(move || {
            wait.recv().map_err(|e| e.to_string())?;
            Ok(vec![vec!["Name".into()], vec!["Ann".into()]])
        });
        assert!(run.poll().is_none());
        go.send(()).unwrap();
        assert_eq!(wait_for(&run).unwrap()[1], ["Ann"]);
        let died = Running::start(|| panic!("driver crashed"));
        assert!(wait_for(&died).is_err());
        let (go, wait) = mpsc::channel::<()>();
        drop(Running::<()>::start(move || {
            wait.recv().ok();
            Err("late".into())
        }));
        go.send(()).unwrap();
    }
}
