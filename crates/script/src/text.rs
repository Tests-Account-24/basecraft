//! Script steps as FileMaker shows them in the Script Workspace:
//! `Set Field [ Contacts::Name ; "x" ]`, `If [ … ]`, `# comment`,
//! disabled steps prefixed with `//`, and the indentation of blocks.

use engine::Database;
use fmp12::scripts::{
    Calc, FieldRef, LayoutDest, RecordDest, Script, SortOrder, Step, StepParams, Target, id, opt,
};

/// Names of fields, occurrences, layouts and scripts for step text, and
/// the reverse lookup for compiling calculations typed by the user.
pub struct Names<'a> {
    pub db: &'a Database,
    pub scripts: &'a [Script],
}

/// The custom functions of `db`, without its folders.
fn functions(db: &Database) -> impl Iterator<Item = &fmp12::custom_functions::CustomFunction> {
    (db.custom_functions.list.iter()).filter(|f| f.kind == fmp12::custom_functions::Kind::Function)
}

impl fmp12::calc::Names for Names<'_> {
    fn custom_function(&self, id: u32) -> Option<String> {
        Some(functions(self.db).find(|f| f.id == id)?.name.clone())
    }
    fn field(&self, to: u32, field: u32) -> Option<String> {
        Some(self.db.table_of(to)?.field(field)?.name.clone())
    }
    fn occurrence(&self, to: u32) -> Option<String> {
        Some(
            self.db
                .occurrences
                .iter()
                .find(|o| o.id == to)?
                .name
                .clone(),
        )
    }
}

impl fmp12::calc::Resolve for Names<'_> {
    fn custom_functions(&self) -> Vec<(u32, String, usize)> {
        functions(self.db)
            .map(|f| (f.id, f.name.clone(), f.params.len()))
            .collect()
    }
    fn occurrences(&self) -> Vec<(u32, String)> {
        self.db
            .occurrences
            .iter()
            .map(|o| (o.id, o.name.clone()))
            .collect()
    }
    fn fields(&self, to: u32) -> Vec<(u32, String)> {
        self.db.table_of(to).map_or_else(Vec::new, |t| {
            t.fields.iter().map(|f| (f.id, f.name.clone())).collect()
        })
    }
}

impl Names<'_> {
    /// Source text of a calculation (`<error>` if it does not decode), its
    /// numbers in the active locale: [`Names::compile_typed`] reads it back.
    pub fn calc(&self, c: &Calc) -> String {
        c.text(self).map_or_else(
            |_| "<error>".into(),
            |s| calc::parser::localize(&s, self.db.active_locale()),
        )
    }

    pub fn field_ref(&self, f: &FieldRef) -> String {
        let to = fmp12::calc::Names::occurrence(self, f.to).unwrap_or_else(|| "?".into());
        let name = fmp12::calc::Names::field(self, f.to, f.field).unwrap_or_else(|| "?".into());
        if f.repetition > 1 {
            format!("{to}::{name}[{}]", f.repetition)
        } else {
            format!("{to}::{name}")
        }
    }

    pub fn layout(&self, id: u32) -> String {
        self.db
            .layouts
            .iter()
            .find(|l| l.id == id)
            .map_or_else(|| "<unknown>".into(), |l| l.name.clone())
    }

    pub fn script(&self, id: u32) -> String {
        self.scripts
            .iter()
            .find(|s| s.id == id)
            .map_or_else(|| "<unknown>".into(), |s| s.name.clone())
    }

    /// Compiles `src` (script context: field references name their TO).
    pub fn compile(&self, src: &str) -> Result<Calc, fmp12::calc::CompileError> {
        fmp12::calc::compile(src, 0, self).map(|c| Calc(c.tokens))
    }

    /// [`Names::compile`] for a formula the user typed: read with the
    /// file's active locale ([`typed`]).
    pub fn compile_typed(&self, src: &str) -> Result<Calc, fmp12::calc::CompileError> {
        self.compile(&typed(src, self.db)?)
    }
}

/// A formula the user typed, in the active locale (LOC-01 §2.4.1), as the
/// compiler reads it: in fr-FR `1,5` is a number and `1.5` is refused.
pub fn typed(src: &str, db: &engine::Database) -> Result<String, fmp12::calc::CompileError> {
    calc::parser::typed(src, db.active_locale()).map_err(|e| fmp12::calc::syntax_error(src, e))
}

/// The step as one line of FileMaker step text (no indentation).
pub fn step_text(s: &Step, n: &Names) -> String {
    step_text_in(s, n, false)
}

/// [`step_text`] as FileMaker's French UI shows it when `fr`: French step
/// names and labels, `Nom [a; b]` instead of `Name [ a ; b ]`.
/// Calculations keep their English function names.
pub fn step_text_in(s: &Step, n: &Names, fr: bool) -> String {
    step_text_with(s, n, fr, &|c| c)
}

/// [`step_text_in`] with each calculation shown as `formula` gives it, and
/// nothing else of the line: a comment or a text stays as typed.
pub fn step_text_with(s: &Step, n: &Names, fr: bool, formula: &dyn Fn(String) -> String) -> String {
    let calc = |c: &Calc| formula(n.calc(c));
    let w = |en: &'static str| if fr { label_fr(en) } else { en };
    let on = |b: bool| w(if b { "On" } else { "Off" });
    let name = if fr { step_name_fr(s.id) } else { s.name() }
        .map_or_else(|| format!("<unknown> [{}]", s.id), str::to_string);
    let c = |c: &Option<Calc>| c.as_ref().map(calc).unwrap_or_default();
    let mut args: Vec<String> = Vec::new();
    match &s.params {
        StepParams::Comment(t) => {
            let t = if t.is_empty() {
                String::new()
            } else {
                format!("# {t}")
            };
            return if s.enabled { t } else { format!("// {t}") };
        }
        StepParams::Switch(b) => args.push(on(*b).into()),
        StepParams::Condition(x) => args.push(c(x)),
        StepParams::PerformScript { script, parameter } => {
            let name = match (script, s.script_source()) {
                // 🔸 Not the script of this file with that number.
                (Some(i), Some(src)) if fr => {
                    format!("<script {i} de la source de données {src}>")
                }
                (Some(i), Some(src)) => format!("<script {i} of data source {src}>"),
                (i, _) => i.map_or_else(|| "<unknown>".into(), |i| n.script(i)),
            };
            args.push(format!("\u{201C}{name}\u{201D}"));
            if parameter.is_some() {
                args.push(format!("{}{}", w("Parameter: "), c(parameter)));
            }
        }
        StepParams::ExitScript(x) => {
            if x.is_some() {
                args.push(format!("{}{}", w("Text Result: "), c(x)));
            }
        }
        StepParams::SetVariable {
            name,
            value,
            repetition,
        } => {
            let rep = repetition
                .as_ref()
                .map(calc)
                .filter(|r| r != "1")
                .map(|r| format!("[{r}]"))
                .unwrap_or_default();
            args.push(format!("{name}{rep}"));
            args.push(format!("{}{}", w("Value: "), c(value)));
        }
        StepParams::SetField {
            field,
            value,
            repetition,
        } => {
            if let Some(f) = field {
                args.push(repeated(n, f, repetition.as_ref().map(calc)));
            }
            args.push(c(value));
        }
        StepParams::InsertText {
            target,
            text,
            select,
        } => {
            if *select {
                args.push(w("Select").into());
            }
            match target {
                Target::Field(f) => args.push(format!("{}{}", w("Target: "), n.field_ref(f))),
                Target::Variable(v) => args.push(format!("{}{v}", w("Target: "))),
                Target::None => {}
            }
            args.push(if fr {
                format!("\u{201C}{text}\u{201D}")
            } else {
                format!("\"{text}\"")
            });
        }
        StepParams::GoToLayout { dest, .. } => args.push(match dest {
            LayoutDest::Current => w("current layout").into(),
            LayoutDest::Original => w("original layout").into(),
            LayoutDest::Layout(l) => format!("\u{201C}{}\u{201D}", n.layout(*l)),
            LayoutDest::NameByCalc(x) => format!("{}{}", w("Name by calculation: "), calc(x)),
            LayoutDest::NumberByCalc(x) => {
                format!("{}{}", w("Number by calculation: "), calc(x))
            }
        }),
        StepParams::GoToRecord {
            dest,
            exit_after_last,
            dialog,
        } => {
            match dest {
                RecordDest::First => args.push(w("First").into()),
                RecordDest::Last => args.push(w("Last").into()),
                RecordDest::Previous => args.push(w("Previous").into()),
                RecordDest::Next => args.push(w("Next").into()),
                RecordDest::ByCalc(x) => {
                    args.push(format!("{}{}", w("With dialog: "), on(*dialog)));
                    args.push(calc(x));
                }
            }
            if matches!(dest, RecordDest::Previous | RecordDest::Next) {
                args.push(format!(
                    "{}{}",
                    w("Exit after last: "),
                    on(*exit_after_last)
                ));
            }
        }
        StepParams::GoToField { field, select } => {
            if *select {
                args.push(w("Select/perform").into());
            }
            if let Some(f) = field {
                args.push(repeated(n, f, s.raw_params.calc(10).as_ref().map(calc)));
            }
        }
        StepParams::GoToObject { name, repetition } => {
            args.push(format!("{}{}", w("Object Name: "), c(name)));
            if repetition.is_some() {
                args.push(format!("{}{}", w("Repetition: "), c(repetition)));
            }
        }
        StepParams::ShowCustomDialog {
            title,
            message,
            inputs,
            ..
        } => {
            args.push(c(title));
            args.push(c(message));
            for i in inputs {
                match &i.target {
                    Target::Field(f) => args.push(n.field_ref(f)),
                    Target::Variable(v) => args.push(v.clone()),
                    Target::None => {}
                }
            }
        }
        StepParams::Records { dialog, count } => {
            if s.id != id::NEW_RECORD && s.id != id::DUPLICATE_RECORD {
                args.push(format!("{}{}", w("With dialog: "), on(*dialog)));
            }
            if count.is_some() {
                args.push(c(count));
            }
        }
        StepParams::Commit {
            dialog,
            skip_validation,
            ..
        } => {
            if *skip_validation {
                args.push(w("Skip data entry validation").into());
            }
            args.push(format!("{}{}", w("With dialog: "), on(*dialog)));
        }
        StepParams::Find {
            pause,
            restore,
            requests,
        } => {
            if s.id == id::ENTER_FIND_MODE {
                args.push(format!("{}{}", w("Pause: "), on(*pause)));
            }
            if *restore && !requests.is_empty() {
                args.push(w("Restore").into());
            }
        }
        StepParams::Mode { pause } => args.push(format!("{}{}", w("Pause: "), on(*pause))),
        StepParams::Sort {
            dialog,
            restore,
            keys,
        } => {
            if *restore && !keys.is_empty() {
                args.push(w("Restore").into());
            }
            args.push(format!("{}{}", w("With dialog: "), on(*dialog)));
        }
        StepParams::RefreshWindow { flush_joins, .. } => {
            if *flush_joins {
                args.push(w("Flush cached join results").into());
            }
        }
        StepParams::Pause(d) => args.push(match d {
            Some(d) => format!("{}{}", w("Duration (seconds): "), calc(d)),
            None => w("Indefinitely").into(),
        }),
        // SCR-13 v1.6. 🔸 How the serial numbers are listed.
        StepParams::Other if matches!(s.id, id::RELOOKUP | id::REPLACE_FIELD_CONTENTS) => {
            let dialog = s.options & crate::io::NO_DIALOG == 0;
            args.push(format!("{}{}", w("With dialog: "), on(dialog)));
            if let Some(f) = s.inline_field() {
                args.push(n.field_ref(&f));
            }
            if s.id == id::REPLACE_FIELD_CONTENTS {
                // Nothing for a step that does not say (406 when it runs).
                match s.raw_params.byte(1) {
                    Some(3) => args.push(c(&s.raw_params.calc(0))),
                    Some(2) => args.push(w("Serial numbers").into()),
                    Some(1) => args.push(w("Current contents").into()),
                    _ => {}
                }
                if s.raw_params.byte(6) == Some(0) {
                    args.push(w("Skip auto-enter options").into());
                }
            }
        }
        // REC-07 §2.10: the options set.
        StepParams::Other if s.id == id::OPEN_TRANSACTION => {
            for (bit, l) in [
                (0x1000, "Skip auto-enter options"),
                (opt::SKIP_VALIDATION, "Skip data entry validation"),
                (0x200, "Override ESS locking conflicts"),
            ] {
                if s.options & bit != 0 {
                    args.push(w(l).into());
                }
            }
        }
        // Revert Transaction (REC-07 §2.9): the calculations its options
        // turn on.
        StepParams::Other if s.id == 207 => {
            for (p, bit, l) in [
                (0, 0x100, "Condition: "),
                (1, 0x200, "Error code: "),
                (2, 0x200, "Error message: "),
            ] {
                if let Some(x) = s.raw_params.calc(p).filter(|_| s.options & bit != 0) {
                    args.push(format!("{}{}", w(l), calc(&x)));
                }
            }
        }
        // The PDF steps (SCR-23 §2.1).
        StepParams::Other if matches!(s.id, 242 | 244..=246) => {
            use crate::datafiles::{CLOSE_PDF, PRINT_PDF};
            let from = if s.id == PRINT_PDF { 132 } else { 139 };
            let target = s
                .raw_params
                .get(&[], from)
                .is_some_and(|b| b.last() == Some(&1));
            let label = if s.id == CLOSE_PDF {
                "Save as: "
            } else {
                "From: "
            };
            args.push(format!(
                "{}{}",
                w(label),
                w(match (target, s.id) {
                    (false, _) => "File",
                    (true, CLOSE_PDF) => "Target",
                    (true, _) => "Source",
                })
            ));
            if target {
                match (s.raw_params.text(32), s.inline_field()) {
                    (Some(v), _) => args.push(v),
                    (None, Some(f)) => args.push(n.field_ref(&f)),
                    (None, None) => {}
                }
                if let Some(x) = s.raw_params.calc(0) {
                    args.push(calc(&x));
                }
            } else {
                let paths = s.raw_params.get(&[128], 130).unwrap_or_default();
                let paths = crate::files::decode_path_list(&paths);
                args.extend(paths.iter().map(|p| format!("\"{p}\"")));
                if s.id == CLOSE_PDF {
                    args.push(format!(
                        "{}{}",
                        w("Create folders: "),
                        on(s.options & 0x200 != 0)
                    ));
                }
            }
            if s.id == PRINT_PDF {
                let dialog = s.options & crate::io::NO_DIALOG == 0;
                args.push(format!("{}{}", w("With dialog: "), on(dialog)));
            }
        }
        StepParams::None | StepParams::Other => {}
    }
    // IO-05 v1.1 I11: `Importer enregistrements [Avec boîte de
    // dialogue:Non; Table: fnd; DSN : BCTEST; Texte SQL : <query>; Ajouter;
    // Windows ANSI]`, the table, method and character set once an import
    // order is set. The whole query: the Script Workspace cuts it to its
    // width.
    if s.id == 35
        && s.arg == crate::io::ODBC
        && let Some(crate::io::StoredSource::Odbc { dsn, query, .. }) =
            crate::io::import_source(&s.raw_params)
    {
        let dialog = s.options & crate::io::NO_DIALOG == 0;
        args.push(format!("{}{}", w("With dialog: "), on(dialog)));
        let order = crate::io::import_spec(&s.raw_params);
        if let Some(o) = &order {
            let t = fmp12::calc::Names::occurrence(n, o.to).unwrap_or_else(|| "?".into());
            args.push(format!("{}{t}", w("Table: ")));
        }
        args.push(format!("{}{dsn}", w("DSN: ")));
        if let Some(q) = query {
            args.push(format!("{}{q}", w("SQL Text: ")));
        }
        if let Some(o) = &order {
            // IO-05 v1.2 I14; 🔸 method 02 (*Mettre à jour*) and
            // character-set byte 04 were not seen.
            args.push(
                w(match o.action {
                    1 => "Replace",
                    2 => "Update",
                    _ => "Add",
                })
                .into(),
            );
            args.push(
                w(match o.charset {
                    1 => "DOS",
                    2 => "Macintosh",
                    3 => "Unicode",
                    4 | 5 => "UTF-8",
                    _ => "Windows ANSI",
                })
                .into(),
            );
        }
    }
    let text = if args.is_empty() {
        name
    } else if fr {
        format!("{name} [{}]", args.join("; "))
    } else {
        format!("{name} [ {} ]", args.join(" ; "))
    };
    if s.enabled {
        text
    } else {
        format!("// {text}")
    }
}

/// Field `f` with its repetition by calculation, `rep`, when it has no
/// fixed one (SCR-D2 R13).
fn repeated(n: &Names, f: &FieldRef, rep: Option<String>) -> String {
    match rep.filter(|_| f.repetition == 0) {
        Some(r) => format!(
            "{}[{r}]",
            n.field_ref(&FieldRef {
                repetition: 1,
                ..*f
            })
        ),
        None => n.field_ref(f),
    }
}

/// Labels of the step text in FileMaker 26's French UI, as it shows them in
/// the Script Workspace (read from its window through UI Automation).
fn label_fr(en: &'static str) -> &'static str {
    match en {
        "On" => "Oui",
        "Off" => "Non",
        "Parameter: " => "Paramètre:",
        "Text Result: " => "Texte de résultat:",
        "Value: " => "Valeur: ",
        "Select" => "Sélectionner",
        "Target: " => "Cible:",
        "original layout" => "modèle d'origine",
        "current layout" => "modèle actuel",
        // REC-07 §2.9, §2.10.
        "Condition: " => "Condition:",
        "Error code: " => "Code d'erreur:",
        "Error message: " => "Message d'erreur:",
        "Override ESS locking conflicts" => "Outrepasser les conflits de verrouillage ESS",
        // SCR-23 §2.1.
        "From: " => "De:",
        "Save as: " => "Enregistrer sous:",
        "File" => "Fichier",
        "Target" => "Cible",
        "Create folders: " => "Créer des dossiers:",
        // FileMaker shows the calculation alone.
        "Name by calculation: " | "Number by calculation: " => "",
        "First" => "Premièr(e)",
        "Last" => "Dernièr(e)",
        "Previous" => "Précédent(e)",
        "Next" => "Suivant(e)",
        "With dialog: " => "Avec boîte de dialogue:",
        "Exit after last: " => "Sortie après dernière:",
        "Select/perform" => "Sélectionner/exécuter",
        "Object Name: " => "Nom d'objet : ",
        "Repetition: " => "Valeur nº : ",
        "Skip data entry validation" => "Ignorer la validation lors de la saisie des données",
        "Pause: " => "Pause:",
        "Restore" => "Rétablir",
        "Flush cached join results" => "Vider résultats de jointure en mémoire cache",
        "Duration (seconds): " => "Durée (secondes) : ",
        "Indefinitely" => "Indéfiniment",
        // IO-05 §2.6.
        "DSN: " => "DSN : ",
        "SQL Text: " => "Texte SQL : ",
        // IO-05 v1.1 I11.
        "Table: " => "Table: ",
        "Add" => "Ajouter",
        // SCR-13 v1.6.
        "Current contents" => "Contenu actuel",
        "Serial numbers" => "Numéros de série",
        "Skip auto-enter options" => "Ignorer les options de saisie automatique",
        "Replace" => "Remplacer",
        "Update" => "Mettre à jour",
        "DOS" => "DOS OEM",
        "Macintosh" => "Mac Romain",
        other => other,
    }
}

/// Step names in FileMaker 26's French UI (Script Workspace step list and
/// palette, read through UI Automation), by step id. Some steps keep their
/// English name there.
pub fn step_name_fr(id: u16) -> Option<&'static str> {
    Some(match id {
        89 => "# (commentaire)",
        1 => "Exécuter script",
        3 => "Enregistrer en XML",
        4 => "Rubrique suivante",
        5 => "Rubrique précédente",
        6 => "Activer modèle",
        7 => "Nouvel enreg./requête",
        8 => "Dupliquer enreg./requête",
        9 => "Supprimer enreg./requête",
        10 => "Supprimer tous enreg.",
        11 => "Insérer à partir de l'index",
        12 => "Insérer depuis dern. consulté",
        13 => "Insérer date du jour",
        14 => "Insérer heure actuelle",
        16 => "Afficher enreg/requête/page",
        17 => "Activer rubrique",
        18 => "Vérifier sélection",
        19 => "Vérifier enregistrement",
        20 => "Vérifier enreg. trouvés",
        21 => "Annuler tri des enreg.",
        22 => "Mode Recherche",
        23 => "Afficher tous les enreg.",
        24 => "Modifier la recherche",
        25 => "Ignorer enregistrement",
        26 => "Ignorer plusieurs enreg.",
        27 => "Afficher enreg. ignorés uniquement",
        28 => "Exécuter la recherche",
        29 => "Afficher/masquer barres d'outils",
        30 => "Format affichage",
        31 => "Ajuster fenêtre",
        32 => "Ouvrir Aide",
        33 => "Ouvrir fichier",
        34 => "Fermer fichier",
        35 => "Importer enregistrements",
        36 => "Exporter enregistrements",
        37 => "Enregistrer une copie",
        38 => "Ouvrir Gérer la base de données",
        39 => "Trier enregistrements",
        40 => "Mettre à jour contenu rubrique",
        41 => "Mode Prévisualisation",
        42 => "Configuration impression",
        43 => "Imprimer",
        44 => "Quitter application",
        45 => "Annuler/Rétablir",
        46 => "Couper",
        47 => "Copier",
        48 => "Coller",
        49 => "Effacer",
        50 => "Sélectionner tout",
        51 => "Rétablir enreg./requête",
        55 => "Mode Utilisation",
        56 => "Insérer image",
        57 => "Emettre événement",
        59 => "Insérer QuickTime",
        60 => "Insérer nom de l'utilisateur actuel",
        61 => "Insérer texte",
        62 => "Suspendre/reprendre script",
        63 => "Envoyer courrier",
        64 => "Emettre Exécution DDE",
        65 => "Composer numéro",
        66 => "Prononcer",
        67 => "Exécuter AppleScript",
        68 => "Si",
        69 => "Sinon",
        70 => "Fin de si",
        71 => "Boucle",
        72 => "Fin de boucle si",
        73 => "Fin de boucle",
        74 => "Activer enregistrements liés",
        75 => "Valider enreg./requêtes",
        76 => "Définir rubrique",
        77 => "Insérer résultat du calcul",
        78 => "Insérer objet",
        79 => "Figer fenêtre",
        80 => "Rafraîchir fenêtre",
        81 => "Faire défiler fenêtre",
        82 => "Nouveau fichier",
        83 => "Modifier mot de passe",
        84 => "Multi-utilisateur",
        85 => "Autoriser l'annulation par l'utilisateur",
        86 => "Gestion erreurs",
        87 => "Ouvrir boîte dial. person.",
        88 => "Ouvrir l’espace de travail de script",
        90 => "Interrompre script",
        91 => "Remplacer contenu rubrique",
        92 => "Afficher/masquer réglette texte",
        93 => "Signal sonore",
        94 => "Formats du système",
        95 => "Récupérer fichier",
        96 => "Enregistrer une copie en tant que module d'extension",
        97 => "Agrandir/réduire",
        98 => "Copier tous enreg./requêtes",
        99 => "Activer rangée externe",
        101 => "Copier enreg./requête",
        102 => "Vider mémoire cache",
        103 => "Fin de script",
        104 => "Supprimer rangée externe",
        105 => "Ouvrir les réglages",
        106 => "Orthographes proposées",
        107 => "Options d'orthographe",
        108 => "Sélectionner des dictionnaires",
        109 => "Dictionnaire utilisateur",
        111 => "Ouvrir URL",
        112 => "Ouvrir Gérer les listes de valeurs",
        113 => "Ouvrir Partage",
        114 => "Ouvrir Options fichier",
        115 => "Autoriser barre de texte",
        116 => "Définir valeur en série suiv.",
        117 => "Exécuter SQL",
        118 => "Ouvrir Hôtes",
        119 => "Déplacer/redimensionner fenêtre",
        120 => "Organiser toutes les fenêtres",
        121 => "Fermer fenêtre",
        122 => "Nouvelle fenêtre",
        123 => "Sélectionner fenêtre",
        124 => "Définir titre de fenêtre",
        125 => "Sinon si",
        126 => "Restreindre ensemble trouvé",
        127 => "Développer ensemble trouvé",
        128 => "Rechercher et remplacer",
        129 => "Ouvrir Rech. et remplacer",
        130 => "Définir sélection",
        131 => "Insérer fichier",
        132 => "Exporter contenu de rubrique",
        133 => "Ouvrir enreg./requête",
        134 => "Ajouter compte",
        135 => "Supprimer compte",
        136 => "Réinit. mot de passe compte",
        137 => "Activer compte",
        138 => "Reconnexion",
        139 => "Convertir fichier",
        140 => "Ouvrir Gérer les sources de données",
        141 => "Définir variable",
        142 => "Installer jeu de menus",
        143 => "Sauvegarder en Excel",
        144 => "Sauvegarder en PDF",
        145 => "Aller à l'objet",
        146 => "Définir Web Viewer",
        147 => "Définir rubrique par nom",
        148 => "Installer un script sur temporisation",
        149 => "Ouvrir Modifier les recherches enregistrées",
        150 => "Exécuter une recherche rapide",
        151 => "Ouvrir Gérer les modèles",
        152 => "Enregistrer en lien snapshot",
        154 => "Trier enreg. par rubrique",
        155 => "Rech. enreg. concordants",
        156 => "Ouvrir Gérer les conteneurs",
        157 => "Installer le fichier de plug-in",
        158 => "Insérer PDF",
        159 => "Insérer audio/vidéo",
        160 => "Insérer depuis URL",
        161 => "Insérer depuis appareil",
        164 => "Exécuter script sur serveur",
        165 => "Ouvrir Gérer les thèmes",
        166 => "Afficher/masquer barre de menu",
        167 => "Actualiser objet",
        168 => "Activer les animations d'objets",
        169 => "Fermer Popover",
        172 => "Ouvrir Upload vers hôte",
        174 => "Activer le clavier tactile",
        175 => "Exécuter JavaScript dans Web Viewer",
        176 => "Définir les orientations autorisées",
        177 => "Lire AVPlayer",
        178 => "Régler l'état de lecture AVPlayer",
        179 => "Définir options AVPlayer",
        180 => "Actualiser la table externe",
        181 => "Obtenir le chemin du dossier",
        182 => "Tronquer la table",
        183 => "Ouvrir Favoris",
        184 => "Open Starter Solution",
        185 => "Configurer un script de surveillance de zone",
        187 => "Configurer une notification locale",
        188 => "Vérifier l'existence du fichier",
        189 => "Obtenir la taille du fichier",
        190 => "Créer un fichier de données",
        191 => "Ouvrir un fichier de données",
        192 => "Écrire dans le fichier de données",
        193 => "Lire depuis le fichier de données",
        194 => "Obtenir la position dans le fichier de données",
        195 => "Définir la position dans le fichier de données",
        196 => "Fermer le fichier de données",
        197 => "Supprimer le fichier",
        199 => "Renommer le fichier",
        200 => "Activer la journalisation des erreurs",
        201 => "Configurer lecture du protocole NFC",
        202 => "Configurer le modèle de Machine Learning",
        203 => "Exécuter FileMaker Data API",
        205 => "Ouvrir une transaction",
        206 => "Valider la transaction",
        207 => "Annuler la transaction",
        208 => "Définir un identifiant de session",
        209 => "Définir le dictionnaire",
        210 => "Exécuter script sur serveur avec rappel",
        211 => "Déclencher un flux Claris Connect",
        212 => "Configurer le compte IA",
        213 => "Peaufiner le modèle",
        214 => "Exécuter une requête SQL en langage naturel",
        215 => "Insérer l'intégration",
        216 => "Insérer l'intégration dans le jeu trouvé",
        217 => "Définir la journalisation des appels d'IA",
        218 => "Effectuer une recherche sémantique",
        219 => "Exécuter une action RAG",
        220 => "Générer une réponse à partir du modèle",
        221 => "Effectuer une recherche en langage naturel",
        222 => "Configurer un modèle de régression",
        223 => "Définir Annuler la transaction sur erreur",
        224 => "Execute URL",
        225 => "Sauvegarder les enregistrements au format JSONL",
        226 => "Configurer un modèle de prompt",
        227 => "Configurer un compte RAG",
        228 => "Accéder à la liste des enregistrements",
        237 => "Purger les cookies du Web Viewer",
        238 => "Configurer les données persistantes",
        239 => "Validate Scripts",
        240 => "Insérer des légendes d'images dans le jeu trouvé",
        241 => "Insérer une légende d'image",
        242 => "Imprimer le PDF",
        243 => "Créer un PDF",
        244 => "Ajouter au PDF",
        245 => "Fermer le PDF",
        246 => "Ouvrir un PDF",
        247 => "Annuler le PDF",
        _ => return None,
    })
}

/// Indentation level of each step: one more inside If/Else If/Else and
/// Loop blocks.
pub fn indents(steps: &[Step]) -> Vec<usize> {
    let mut depth: usize = 0;
    steps
        .iter()
        .map(|s| match s.id {
            id::ELSE_IF | id::ELSE => depth.saturating_sub(1),
            id::END_IF | id::END_LOOP => {
                depth = depth.saturating_sub(1);
                depth
            }
            id::IF | id::LOOP => {
                depth += 1;
                depth - 1
            }
            _ => depth,
        })
        .collect()
}

/// Sort keys as text, for the Sort Records editor.
pub fn sort_key_text(k: &fmp12::graph::SortKey, n: &Names) -> String {
    let o = match k.order {
        SortOrder::Ascending => "ascending",
        SortOrder::Descending => "descending",
        SortOrder::Custom(_) => "custom",
        SortOrder::CustomReversed(_) => "custom, reversed",
    };
    format!("{} ({o})", n.field_ref(&k.at()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indentation() {
        let st = |i: u16| Step {
            id: i,
            enabled: true,
            ..Default::default()
        };
        let steps: Vec<Step> = [
            id::IF,
            id::BEEP,
            id::ELSE_IF,
            id::LOOP,
            id::BEEP,
            id::END_LOOP,
            id::ELSE,
            id::END_IF,
            id::BEEP,
        ]
        .into_iter()
        .map(st)
        .collect();
        assert_eq!(indents(&steps), [0, 1, 0, 1, 2, 1, 0, 0, 0]);
    }

    fn names_of(db: &mut Database) {
        let mut f = fmp12::custom_functions::CustomFunction::default();
        (f.id, f.name) = (7, "Twice".into());
        f.params = vec!["n".into()];
        db.custom_functions.list.push(f);
    }

    /// A call of a custom function compiles and reads back, and only the
    /// formulas of a line go through `formula`.
    #[test]
    fn custom_functions_in_step_text() -> Result<(), Box<dyn std::error::Error>> {
        let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("t")?)?;
        let mut db = Database::load(&file)?;
        names_of(&mut db);
        let n = Names {
            db: &db,
            scripts: &[],
        };
        let c = n.compile("Twice ( 2 )").map_err(|e| format!("{e:?}"))?;
        assert_eq!(n.calc(&c), "Twice ( 2 )");
        let mut s = Step::new(id::SET_VARIABLE);
        s.params = StepParams::SetVariable {
            name: "$Twice".into(),
            value: Some(c),
            repetition: None,
        };
        let up = |t: String| t.to_uppercase();
        assert_eq!(
            step_text_with(&s, &n, false, &up),
            "Set Variable [ $Twice ; Value: TWICE ( 2 ) ]"
        );
        Ok(())
    }

    /// Revert Transaction and the PDF steps show their options.
    #[test]
    fn options_in_step_text() -> Result<(), Box<dyn std::error::Error>> {
        let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("t")?)?;
        let db = Database::load(&file)?;
        let n = Names {
            db: &db,
            scripts: &[],
        };
        let mut s = Step::new(207);
        let c = n.compile("5001").map_err(|e| format!("{e:?}"))?;
        s.raw_params.set_calc(1, Some(&c));
        assert_eq!(step_text(&s, &n), "Revert Transaction");
        s.options |= 0x200;
        assert_eq!(step_text(&s, &n), "Revert Transaction [ Error code: 5001 ]");
        let pdf = step_text(&Step::new(246), &n);
        assert!(pdf.ends_with("[ From: File ]"), "{pdf}");
        Ok(())
    }
}
