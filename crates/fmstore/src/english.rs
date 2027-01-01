//! FileMaker's French texts of this crate and of those under the interface
//! (`calc`, `engine`, `script`…) in English: the specs give the French ones,
//! which the code keeps; an English interface shows [`english`]'s. 🔸 The
//! English words are BaseCraft's own, not FileMaker's.

use std::cell::Cell;

thread_local! {
    static ENGLISH: Cell<bool> = const { Cell::new(false) };
}

/// The interface of this thread is in English: [`shown`] translates.
pub fn set_english(on: bool) {
    ENGLISH.with(|e| e.set(on));
}

/// [`set_english`]'s setting.
pub(crate) fn is_english() -> bool {
    ENGLISH.with(Cell::get)
}

/// `text` in the interface's language.
pub fn shown(text: &str) -> String {
    match ENGLISH.with(Cell::get) {
        true => english(text),
        false => text.to_string(),
    }
}

/// `text` in English: as a whole, else line by line, else a sentence after
/// « file: »; what is not in [`TEXTS`] (a name, a text of the user's) stays
/// as it is.
pub fn english(text: &str) -> String {
    if let Some(s) = translated(text) {
        return s;
    }
    if text.contains('\n') {
        return text.split('\n').map(english).collect::<Vec<_>>().join("\n");
    }
    let words = text.trim_start();
    if words.len() < text.len() {
        return format!("{}{}", &text[..text.len() - words.len()], english(words));
    }
    match text.split_once(": ").filter(|_| text.ends_with('.')) {
        Some((before, s)) => format!("{before}: {}", english(s)),
        None => text.to_string(),
    }
}

fn translated(text: &str) -> Option<String> {
    TEXTS.iter().find_map(|(fr, en)| fill(fr, en, text))
}

/// `en` with what `text` has where `fr` has `{}` (as it is) or `{t}` (in
/// English), in the same order; `None` when `text` is not `fr`.
fn fill(fr: &str, en: &str, text: &str) -> Option<String> {
    let mut parts = fr.split('{');
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut out = en.split("{}");
    let mut made = out.next()?.to_string();
    let mut parts = parts.peekable();
    while let Some(p) = parts.next() {
        let (kind, after) = p.split_once('}')?;
        let at = match parts.peek() {
            Some(_) => rest.find(after)?,
            None => rest.len() - rest.strip_suffix(after).map(|_| after.len())?,
        };
        match kind {
            "t" => made.push_str(&english(&rest[..at])),
            _ => made.push_str(&rest[..at]),
        }
        rest = &rest[at + after.len()..];
        made.push_str(out.next()?);
    }
    rest.is_empty().then_some(made)
}

const TEXTS: &[(&str, &str)] = &[
    // Names given to what is made.
    ("Copie", "Copy"),
    ("Sans titre", "Untitled"),
    ("Sans titre {}", "Untitled {}"),
    ("{} Récupéré.fmp12", "{} Recovered.fmp12"),
    // The standard menus (SCH-08), as the menu bar has them.
    ("Fichier", "File"),
    ("Edition", "Edit"),
    ("\"&Edition\"", "\"&Edit\""),
    ("Affichage", "View"),
    ("\"&Affichage\"", "\"&View\""),
    ("Insertion", "Insert"),
    ("Enregistrements", "Records"),
    ("Aide", "Help"),
    ("Outils", "Tools"),
    ("Fenêtre", "Window"),
    ("Ouvrir fichiers récents", "Open Recent"),
    ("Importer des enregistrements", "Import Records"),
    ("Enregistrer/Envoyer en", "Save/Send Records As"),
    ("Activer le Modèle", "Go to Layout"),
    ("Activer le modèle", "Go to Layout"),
    ("Alignement", "Alignment"),
    ("Gérer", "Manage"),
    ("Rechercher et remplacer", "Find/Replace"),
    ("Police", "Font"),
    ("Interligne", "Line Spacing"),
    ("Partage", "Sharing"),
    ("Activer la requête", "Go to Request"),
    ("Activer l'enregistrement", "Go to Record"),
    ("Afficher la fenêtre", "Show Window"),
    ("Corps", "Size"),
    ("Orthographe", "Spelling"),
    ("Couleur", "Color"),
    ("Recherches enregistrées", "Saved Finds"),
    ("Envoyer", "Send"),
    ("Favoris", "Favorites"),
    ("Hôtes", "Hosts"),
    ("[Menus FileMaker standard]", "[Standard FileMaker Menus]"),
    ("<inconnu>", "<unknown>"),
    // Parts of windows, by name.
    ("en-tête", "header"),
    ("en-tête de colonnes", "column headers"),
    // Their commands.
    ("Quitter", "Exit"),
    ("Annuler", "Undo"),
    ("Rétablir", "Redo"),
    ("Couper", "Cut"),
    ("Copier", "Copy"),
    ("Copi&er", "&Copy"),
    ("Coller", "Paste"),
    ("Effacer", "Clear"),
    ("Tout sélectionner", "Select All"),
    (
        "Exporter le contenu de la rubrique…",
        "Export Field Contents…",
    ),
    ("Réglages…", "Preferences…"),
    ("Mode Utilisation", "Browse Mode"),
    ("Mode Recherche", "Find Mode"),
    ("Mode Modèle", "Layout Mode"),
    ("Mode Prévisualisation", "Preview Mode"),
    ("Afficher sous forme de formulaire", "View as Form"),
    ("Afficher sous forme de liste", "View as List"),
    ("Afficher sous forme de tableau", "View as Table"),
    ("Barre d'outils", "Status Toolbar"),
    (
        "Personnaliser la barre d'outils…",
        "Customize Status Toolbar…",
    ),
    ("Barre de texte", "Formatting Bar"),
    ("Règle", "Ruler"),
    ("Taille réelle", "Actual Size"),
    ("Agrandir", "Zoom In"),
    ("Réduire", "Zoom Out"),
    ("Rechercher et remplacer…", "Find/Replace…"),
    ("Rechercher de nouveau", "Find Again"),
    (
        "Remplacer et poursuivre la recherche",
        "Replace & Find Again",
    ),
    ("Rechercher sélection", "Find Selected"),
    ("Vérifier la sélection…", "Check Selection…"),
    ("Vérifier l'enregistrement…", "Check Record…"),
    ("Tout vérifier…", "Check All…"),
    ("Orthographes proposées…", "Correct Word…"),
    ("Sélectionner des dictionnaires…", "Select Dictionaries…"),
    ("Dictionnaire utilisateur…", "Edit User Dictionary…"),
    ("Copier le style de l'objet", "Copy Object Style"),
    ("Coller le style de l'objet", "Paste Object Style"),
    ("Restaurer modif. dans Style", "Revert Changes to Style"),
    ("Dupliquer", "Duplicate"),
    // The schema editor.
    (
        "La valeur doit être comprise entre 1 et 32767 inclus.",
        "The value must be between 1 and 32767.",
    ),
    (
        "Le nombre maximal de caractères ne peut pas dépasser 65535.",
        "The maximum number of characters cannot exceed 65535.",
    ),
    (
        "Les options de la rubrique « {} » ne peuvent pas être modifiées : BaseCraft ne sait pas lire l'un de ses calculs ({}).",
        "The options of the field “{}” cannot be changed: BaseCraft cannot read one of its calculations ({}).",
    ),
    (
        "Il ne peut y avoir plus d'un chemin d'accès relationnel entre deux tables du graphique. Une autre occurrence de l'une des tables doit être ajoutée au graphique.",
        "There cannot be more than one relational path between two tables in the graph. Another occurrence of one of the tables must be added to the graph.",
    ),
    // A formula that is not one (CAL-01 §2.5).
    (
        "La table indiquée est introuvable.",
        "The specified table cannot be found.",
    ),
    (
        "Le paramètre indiqué est introuvable.",
        "The specified parameter cannot be found.",
    ),
    (
        "La rubrique indiquée est introuvable.",
        "The specified field cannot be found.",
    ),
    (
        "Il manque des paramètres dans cette fonction.",
        "There are too few parameters in this function.",
    ),
    (
        "Il y a trop de paramètres dans cette fonction.",
        "There are too many parameters in this function.",
    ),
    (
        "Fin de calcul non conforme.",
        "The calculation does not end as it should.",
    ),
    (
        "Entrez ici un nombre, une constante de texte, un nom de rubrique ou “(”.",
        "A number, a text constant, a field name or “(” is expected here.",
    ),
    (
        "La fin de ce commentaire est incorrecte.",
        "This comment does not end as it should.",
    ),
    (
        "Cette constante de texte ne se termine pas par un guillemet.",
        "This text constant does not end with a quotation mark.",
    ),
    (
        "Il y a plus de “)” que de “(” ou plus de “(” que de “)”.",
        "There are more “)” than “(” or more “(” than “)”.",
    ),
    (
        "Cette fonction n'existe pas.",
        "This function does not exist.",
    ),
    (
        "Entrez ici un opérateur (+, -, *, …).",
        "An operator (+, -, *, …) is expected here.",
    ),
    (
        "Ce paramètre est incorrect pour la fonction OBTENIR.",
        "This parameter is not one of the Get function.",
    ),
    (
        "Impossible d'évaluer ce nombre.",
        "This number cannot be evaluated.",
    ),
    ("Table non liée", "Unrelated table"),
    ("<Rubrique manquante>", "<Field Missing>"),
    ("<Table manquante>", "<Table Missing>"),
    ("<Table non liée>", "<Unrelated Table>"),
    // A find that finds nothing or cannot run.
    (
        "Aucun enregistrement ne correspond à ces critères de recherche.",
        "No records match this set of find criteria.",
    ),
    (
        "Les critères de recherche fournis ne sont pas valides. Entrer une demande valide avant de poursuivre.",
        "There are no valid criteria in this set of find requests. Enter a valid request before continuing.",
    ),
    (
        "{}: la valeur de cette rubrique doit être une date valable comprise entre l'an 1 et l'an 4000",
        "{}: the value of this field must be a valid date in the range of years 1 to 4000",
    ),
    (
        "{}: la valeur de cette rubrique doit être une heure valable                  (exprimée en heures, heures et minutes ou heures, minutes et                  secondes) au format \"{}\".",
        "{}: the value of this field must be a valid time (hours, hours and minutes or hours, minutes and seconds), such as \"{}\".",
    ),
    (
        "{}: cette rubrique contient un critère de recherche non                  conforme. Acceptez-vous cette valeur non conforme ?",
        "{}: this field contains find criteria that are not valid. Do you accept this value?",
    ),
    // Names, accounts.
    (
        "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément.",
        "Enter a name of 100 characters or fewer for this item.",
    ),
    (
        "La longueur du texte sélectionné est limitée à 100 caractère(s).",
        "The selected text is limited to 100 character(s).",
    ),
    (
        "Ce nom est déjà utilisé. Veuillez indiquer un nom unique.",
        "This name is already in use. Please enter a unique name.",
    ),
    (
        "Le nom “{}” est déjà utilisé. Veuillez indiquer un nom unique.",
        "The name “{}” is already in use. Please enter a unique name.",
    ),
    (
        "Le nom de compte et le mot de passe fournis ne permettent pas d'accéder à ce fichier.",
        "The account and password you entered cannot be used to access this file.",
    ),
    (
        "Le nouveau mot de passe doit être différent de l'ancien mot de passe.",
        "The new password must be different from the old password.",
    ),
    (
        "Les mots de passe indiqués dans les champs “Nouveau mot de passe” et “Retapez le nouveau mot de passe” ne concordent pas. Réessayez.",
        "The passwords in the “New password” and “Confirm new password” boxes do not match. Try again.",
    ),
    (
        "Vous devez modifier le mot de passe de votre compte FileMaker avant d'ouvrir ce fichier.  Veuillez entrer votre ancien mot de passe une fois et votre nouveau mot de passe deux fois.",
        "You must change the password of your FileMaker account before you open this file. Enter your old password once and your new password twice.",
    ),
    (
        "Ces rubriques vous permettent de modifier le mot de passe de votre compte FileMaker. Veuillez entrer votre ancien mot de passe une fois et votre nouveau mot de passe deux fois.",
        "Use these fields to change the password of your FileMaker account. Enter your old password once and your new password twice.",
    ),
    ("Modifier mot de passe", "Change Password"),
    ("Nom de compte :", "Account Name:"),
    ("Mot de passe :", "Password:"),
    ("Ancien mot de passe :", "Old password:"),
    ("Nouveau mot de passe :", "New password:"),
    ("Qualité :", "Quality:"),
    ("Confirmation du mot de passe :", "Confirm new password:"),
    ("Faible", "Weak"),
    ("Modérée", "Moderate"),
    ("Elevée", "Strong"),
    ("Se connecter", "Sign In"),
    ("Se connecter en tant qu'invité", "Sign In as Guest"),
    ("Ouvrir \"{}\"", "Open \"{}\""),
    (
        "Connectez-vous pour ouvrir \"{}\".",
        "Sign in to open \"{}\".",
    ),
    (
        "Accès aux rubriques « aucune » : sa forme stockée n'est pas spécifiée (SEC-02 §2.7). Choisissez « toutes » ou « limité… ».",
        "“No” field access: how a file stores it is not known. Choose “all” or “limited…”.",
    ),
    (
        "Le privilège étendu « {} » ne peut pas être modifié, seulement ses jeux.",
        "The extended privilege “{}” cannot be changed, only the sets that have it.",
    ),
    (
        "Les privilèges étendus ne peuvent pas être supprimés ici.",
        "Extended privileges cannot be deleted here.",
    ),
    ("« {} » : {t}", "“{}”: {}"),
    // Imports, exports, PDF.
    (
        "Impossible de trouver des fichiers appartenant au type de fichier défini dans le dossier spécifié.",
        "No files of the specified type were found in the specified folder.",
    ),
    (
        "{} fichier(s) de “{}” n'ont pu être importés car ils ne sont pas du type spécifié.",
        "{} file(s) of “{}” could not be imported because they are not of the specified type.",
    ),
    (
        "Erreur de script personnalisée : [{}] {}",
        "Custom script error: [{}] {}",
    ),
    ("Texte", "Text"),
    ("Nom du fichier", "File name"),
    ("Chemin d'accès au fichier", "File path"),
    ("Miniature d'image", "Picture thumbnail"),
    (
        "Vous devez indiquer au moins deux rubriques concordantes pour l'option Mettre à jour.",
        "Specify at least two match fields for the Update option.",
    ),
    (
        "Les informations XML/XSL sont insuffisantes pour que l'importation ou l'exportation puisse s'effectuer.",
        "There is not enough XML/XSL information to proceed with the import or export.",
    ),
    (
        "Erreur d'analyse XML : {} Numéro de ligne : {} Numéro de colonne : {}",
        "XML parsing error: {} Line number: {} Column number: {}",
    ),
    (
        "Impossible de convertir le fichier au format sélectionné.",
        "The file cannot be converted to the selected format.",
    ),
    (
        "Aucun fichier PDF n'est ouvert pour effectuer un ajout.",
        "There is no open PDF file to append to.",
    ),
    (
        "Impossible d'ouvrir le fichier PDF car le format n'est pas valide.",
        "The PDF file cannot be opened because its format is not valid.",
    ),
    (
        "Un fichier PDF est déjà ouvert. Les scripts doivent fermer le fichier PDF ouvert avant d'en créer ou d'en ouvrir un autre.",
        "A PDF file is already open. Scripts must close the open PDF file before they create or open another one.",
    ),
    (
        "Le fichier “{}” est requis pour effectuer cette opération mais est introuvable.",
        "The file “{}” is needed for this operation but cannot be found.",
    ),
    (
        "“{}” n'a pu être créé sur ce disque. Changez son nom, libérez de l'espace sur le disque, déverrouillez-le ou sélectionnez un autre disque.",
        "“{}” could not be created on this disk. Change its name, free some space on the disk, unlock it or select another disk.",
    ),
    (
        "Le fichier “{}” n'a pas pu être ouvert. (Introuvable)",
        "The file “{}” could not be opened. (Not found)",
    ),
    (
        "“{}.fmp12” n'est pas autorisé à ouvrir le fichier protégé “{}.fmp12”.",
        "“{}.fmp12” is not authorized to open the protected file “{}.fmp12”.",
    ),
    (
        "“{}” ne peut être ouvert car il est endommagé. Utilisez la commande Récupérer pour récupérer le fichier.",
        "“{}” cannot be opened because it is damaged. Use the Recover command to recover the file.",
    ),
    (
        "“{}” a été créé par la version {} de FileMaker et ne peut pas être ouvert par cette version. Utilisez la version {} pour afficher ce fichier.",
        "“{}” was created by version {} of FileMaker and cannot be opened by this version. Use version {} to view this file.",
    ),
    (
        "Le fichier “{}” n'a pu être ouvert car il doit être converti dans cette version de FileMaker Pro.",
        "“{}” could not be opened because it is in an older format: convert it in FileMaker Pro first.",
    ),
    // Check Consistency and Recover (STO-06): what they show.
    (
        "Le contrôle de cohérence n'a détecté aucun problème.",
        "The consistency check found no problems.",
    ),
    (
        "Avertissement : le contrôle de cohérence a détecté des problèmes au niveau de ce fichier. Utilisez la fonction de récupération de fichier pour générer un nouveau fichier et reconstituer le schéma ou la structure.",
        "Warning: the consistency check found problems in this file. Use Recover to make a new file and rebuild the schema or the structure.",
    ),
    (
        "Récapitulatif du contrôle de cohérence:",
        "Consistency check summary:",
    ),
    ("{} blocs au total.", "{} blocks in total."),
    ("{} blocs traités.", "{} blocks processed."),
    ("{} blocs incorrects.", "{} bad blocks."),
    (
        "La fonction de récupération a constitué une nouvelle base de données sans qu'aucun problème soit détecté. Vous pouvez commencer à utiliser cette nouvelle base de données ; toutefois, contrôlez soigneusement les résultats et prenez soin d'effectuer des sauvegardes régulières de vos bases de données.",
        "Recovery built a new database without finding any problem. You can start using this new database, but check the results carefully and back up your databases regularly.",
    ),
    (
        "AVERTISSEMENT : des problèmes ont été détectés lors de la récupération de la base de données. Consultez le fichier Recuperer.log pour connaître l'emplacement et la gravité des problèmes. N'utilisez PAS le ficher récupéré ; copiez uniquement les données les plus récentes de ce fichier dans une copie de sauvegarde du fichier d'origine.",
        "WARNING: problems were found while recovering the database. See the file Recuperer.log for where they are and how serious they are. Do NOT keep using the recovered file: only copy the most recent data from it into a backup copy of the original file.",
    ),
    (
        "La fonction de récupération a constitué une nouvelle base de données sans qu'aucun problème soit détecté. Toutefois, étant donné que les blocs de données, le schéma et la structure n'ont pas été complètement analysés et reconstitués, des problèmes peuvent subsister dans la nouvelle base de données. La solution la plus sûre consiste à copier les données les plus récentes du fichier récupéré dans une copie de sauvegarde du fichier d'origine au lieu de continuer à utiliser le fichier récupéré. Il est possible d'obtenir de meilleurs résultats en utilisant la commande Récupérer pour reconstituer les blocs de données, le schéma et la structure.",
        "Recovery built a new database without finding any problem. However, the data blocks, the schema and the structure were not all scanned and rebuilt, so problems may remain in the new database. The safest course is to copy the most recent data of the recovered file into a backup copy of the original file instead of keeping the recovered file. Recovering again with the data blocks, the schema and the structure rebuilt may give better results.",
    ),
    (
        "Il est possible d'obtenir de meilleurs résultats en utilisant la commande Récupérer pour reconstituer les blocs de données, le schéma et la structure.",
        "Recovering again with the data blocks, the schema and the structure rebuilt may give better results.",
    ),
    (
        "Remarque : la fonction de récupération ne vérifie que les blocs de données du fichier et génère un nouveau fichier à partir de ces données. Le contrôle de cohérence vérifie tous les blocs du fichier et peut détecter davantage de problèmes dans le fichier d'origine que la fonction de récupération.",
        "Note: recovery only checks the data blocks of the file and makes a new file from this data. The consistency check looks at every block of the file and may find more problems in the original file than recovery does.",
    ),
    (
        "Les autorisations d'accès du fichier ont été endommagées ou altérées. Si vous ne parvenez pas à résoudre le problème, contactez le support technique de Claris.",
        "The access privileges of the file have been damaged or tampered with.",
    ),
    (
        "Le fichier est verrouillé ou en cours d'utilisation.",
        "The file is locked or in use.",
    ),
    (
        "“{}” n'est pas un document FileMaker ou ne peut être ouvert car il est très endommagé.",
        "“{}” is not a FileMaker file, or is too badly damaged to be opened.",
    ),
    (
        "Vous avez choisi d'analyser et de reconstituer le schéma ou la structure du fichier uniquement. Le fichier généré ne doit donc être utilisé que pour extraire des données ou des objets.",
        "You chose not to scan and rebuild both the schema and the structure of the file. The file that is made should only be used to take data or objects from.",
    ),
    ("Résultats de la récupération :", "Recovery results:"),
    (
        "Blocs de fichier : copiés tels quels.",
        "File blocks: copied as they are.",
    ),
    (
        "Blocs de fichier : structure logique copiée.",
        "File blocks: logical structure copied.",
    ),
    (
        "Blocs de fichier : {} blocs analysés et reconstitués, {} blocs de données incorrects ignorés.",
        "File blocks: {} blocks scanned and rebuilt, {} bad data blocks left out.",
    ),
    (
        "Schéma : rubriques et tables analysées, {} éléments modifiés.",
        "Schema: fields and tables scanned, {} items changed.",
    ),
    ("Schéma : non analysé.", "Schema: not scanned."),
    (
        "Structure : analysée ; {} éléments modifiés.",
        "Structure: scanned, {} items changed.",
    ),
    ("Structure : non analysée.", "Structure: not scanned."),
    (
        "Index de rubrique : non modifiés.",
        "Field indexes: not changed.",
    ),
    (
        "Index de rubrique : reconstitués.",
        "Field indexes: rebuilt.",
    ),
    (
        "Index de rubrique : seront reconstitués en fonction des besoins.",
        "Field indexes: will be rebuilt as needed.",
    ),
    // Their log.
    (
        "Horodatage\tNomFichier\tErreur\tMessage",
        "Timestamp\tFilename\tError\tMessage",
    ),
    ("ERREUR : {t}", "ERROR: {}"),
    (
        "*** Contrôle de cohérence démarré, {} bloc(s) à contrôler au total",
        "*** Consistency check started, {} block(s) to check in total",
    ),
    (
        "*** Contrôle de cohérence démarré sur un fichier incorrectement fermé, {} bloc(s) à contrôler au total",
        "*** Consistency check started on a file that was not closed properly, {} block(s) to check in total",
    ),
    (
        "*** Contrôle de cohérence terminé, {} bloc(s) contrôlé(s)",
        "*** Consistency check finished, {} block(s) checked",
    ),
    (
        "ECHEC du contrôle de cohérence ; {} bloc(s) incorrect(s) trouvé(s) sur {} contrôlé(s)",
        "Consistency check FAILED: {} bad block(s) found out of {} checked",
    ),
    (
        "ECHEC du contrôle de cohérence, erreur 805",
        "Consistency check FAILED, error 805",
    ),
    (
        "Réinitialiser numéro de séquence de bloc maximum à {}",
        "Reset the highest block sequence number to {}",
    ),
    (
        "la dernière page {} ne correspond pas à la page de fin de fichier {}",
        "the last page {} is not the page at the end of the file {}",
    ),
    (
        "la page d'index {} pointe vers des données manquantes page {}",
        "index page {} points to missing data on page {}",
    ),
    (
        "l'entrée d'index de la page {} ne correspond pas à la première feuille de la page de données {}",
        "the index entry of page {} is not the first leaf of data page {}",
    ),
    ("page {}, structure incorrecte", "page {}, bad structure"),
    (
        "page {}, structure incorrecte (nœud {} non déclaré)",
        "page {}, bad structure (node {} not declared)",
    ),
    (
        "page {}, lien de page précédente {} incorrect",
        "page {}, bad link to previous page {}",
    ),
    (
        "page {}, lien de page suivante {} incorrect",
        "page {}, bad link to next page {}",
    ),
    (
        "l'index ne mène pas à la première entrée de la page {}, mais à la page {}",
        "the index does not lead to the first entry of page {} but to page {}",
    ),
    ("page {}, {t}, élément ignoré", "page {}, {}, item left out"),
    ("structure incorrecte", "bad structure"),
    (
        "en-tête rempli de zéros incorrect",
        "bad header full of zeros",
    ),
    ("en-tête rempli de zéros", "header full of zeros"),
    ("en-tête impossible à charger", "header that cannot be read"),
    ("données se chevauchant", "overlapping data"),
    ("blocs avec {t} : {}", "blocks with {}: {}"),
    (
        "La page ignorée commence par des données du type : {t}({})",
        "The page left out starts with data of type: {}({})",
    ),
    ("données de table", "table data"),
    ("inconnu", "unknown"),
    ("fichier", "file"),
    ("police", "font"),
    ("polices", "fonts"),
    ("alias de table", "table occurrences"),
    ("rubrique", "field"),
    ("rubriques", "fields"),
    ("liste de valeurs", "value list"),
    ("listes de valeurs", "value lists"),
    ("thème", "theme"),
    ("thèmes", "themes"),
    ("modèle", "layout"),
    ("modèles", "layouts"),
    ("fonction personnalisée", "custom function"),
    ("menu personnalisé", "custom menu"),
    ("menus personnalisés", "custom menus"),
    ("jeu de menus personnalisés", "custom menu set"),
    ("jeux de menus personnalisés", "custom menu sets"),
    (
        "Récupération : catalogue de {t}",
        "Recovering: catalog of {}",
    ),
    (
        "Reconstitution de la liste d'ordre catalogue de {t} : nom | personnalisé | type | référence rapide",
        "Rebuilding the order list of the catalog of {}: name | custom | type | quick reference",
    ),
    ("Récupération : {t} '{}' ({})", "Recovering: {} '{}' ({})"),
    (
        "Récupération de catalogue de {t} omise",
        "Recovery of the catalog of {} skipped",
    ),
    (
        "Dépendances relationnelles supprimées",
        "Relationship dependencies removed",
    ),
    (
        "Récupération des données pour la table '{}'",
        "Recovering the data of table '{}'",
    ),
    (
        "Evaluation de la bibliothèque ({})",
        "Evaluating the library ({})",
    ),
    (
        "Évaluation de la bibliothèque pour les modèles, les thèmes et le stock de données persistantes",
        "Evaluating the library for the layouts, the themes and the persistent data store",
    ),
    (
        "Récupération du schéma omise",
        "Recovery of the schema skipped",
    ),
    (
        "Récupération des index omise",
        "Recovery of the indexes skipped",
    ),
    (
        "Index de valeurs reconstitué pour la rubrique '{}' ; {} élément(s) existe(nt) désormais et la différence par rapport à l'ancien index est {}",
        "Value index rebuilt for field '{}'; it now has {} item(s) and differs from the old index by {}",
    ),
    (
        "Index supprimé pour la rubrique '{}' ; il sera reconstitué en fonction des besoins",
        "Index removed for field '{}'; it will be rebuilt as needed",
    ),
    (
        "Dernier format de page utilisé supprimé",
        "Last page setup used removed",
    ),
    (
        "Derniers paramètres d'impression utilisés supprimés",
        "Last print settings used removed",
    ),
    (
        "Dernières valeurs par défaut de mise en forme de modèle utilisées supprimées",
        "Last layout formatting defaults used removed",
    ),
    (
        "Derniers paramètres de la fenêtre utilisés supprimés",
        "Last window settings used removed",
    ),
    (
        "Derniers ordres d'importation utilisés supprimés",
        "Last import orders used removed",
    ),
    (
        "Derniers ordres d'exportation utilisés supprimés",
        "Last export orders used removed",
    ),
    (
        "Derniers ordres de tri utilisés supprimés",
        "Last sort orders used removed",
    ),
    (
        "Derniers jeux de requêtes utilisés supprimés",
        "Last find request sets used removed",
    ),
    (
        "Derniers jeux trouvés utilisés supprimés",
        "Last found sets used removed",
    ),
    (
        "la récupération de '{}' a échoué",
        "recovery of '{}' failed",
    ),
    (
        "*** Récupération de '{}' démarrée",
        "*** Recovery of '{}' started",
    ),
    (
        "*** Récupération de '{}' terminée",
        "*** Recovery of '{}' finished",
    ),
    (
        "Analyse des blocs et reconstitution du fichier...",
        "Scanning the blocks and rebuilding the file...",
    ),
    (
        "Copie des blocs de fichier tels quels...",
        "Copying the file blocks as they are...",
    ),
    (
        "Copie de la structure logique (Copie compactée)...",
        "Copying the logical structure (compacted copy)...",
    ),
    (
        "la copie ou la reconstitution des blocs de fichier a échoué ; tester une autre option des Options de récupération avancées",
        "copying or rebuilding the file blocks failed; try another of the Advanced Recovery Options",
    ),
    (
        "Analyse terminée, {} page(s) à traiter trouvée(s)",
        "Scan finished, {} page(s) to process found",
    ),
    (
        "Reconstitution de {} page(s) traitée(s), achèvement de la fin du fichier",
        "Rebuilding {} processed page(s), finishing the end of the file",
    ),
    (
        "Copie ou reconstitution des blocs de fichier terminée",
        "Copying or rebuilding the file blocks finished",
    ),
    (
        "La taille du fichier après la récupération est de {} octets",
        "The size of the file after recovery is {} bytes",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_with_values_in_them() {
        let text = "ERREUR : page 7, structure incorrecte, élément ignoré";
        assert_eq!(english(text), "ERROR: page 7, bad structure, item left out");
        assert_eq!(
            english("Récupération : modèle 'police' (4)"),
            "Recovering: layout 'police' (4)",
            "a name stays"
        );
        assert_eq!(english("Mes clients\nrubriques"), "Mes clients\nfields");
        for t in ["", "{}", "Bonjour", "« a » b", "page 7, structure"] {
            assert_eq!(english(t), t);
        }
        assert_eq!(shown("Fenêtre"), "Fenêtre");
        // Each text has as many values in English.
        for (fr, en) in TEXTS {
            assert_eq!(fr.matches('{').count(), en.matches("{}").count(), "{fr}");
        }
    }
}
