//! File › Open Remote…: a file hosted by FileMaker Server, through its
//! Data API (`crates/remote`). Its layouts and records are loaded into the
//! engine, so Browse, Find, sort, List and Table views work as on a local
//! file; committed changes (edits, new and deleted records) go back to the
//! server at once, with each record's modification id.
//!
//! What a Data API client cannot do is refused with a message: schema
//! editing, Layout mode, Manage Security and the file's own scripts (only
//! "Perform Script on Server" runs them, on the server). Not in the web
//! build (no sockets there).
//!
//! The password lives in the dialog only until the login; neither it nor
//! the session token is logged or kept on disk.

use eframe::egui;

use crate::{App, i18n};

/// UI strings: English keys, French as FileMaker 26's French UI writes them.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Open Remote…" => "Ouvrir à distance…",
        "Open Remote File" => "Ouvrir un fichier distant",
        "Host (https://…):" => "Hôte (https://…) :",
        "Database:" => "Base de données :",
        "Account Name:" => "Nom du compte :",
        "Password:" => "Mot de passe :",
        "Accept a self-signed certificate" => "Accepter un certificat auto-signé",
        "Open" => "Ouvrir",
        "Cancel" => "Annuler",
        "Hosted on" => "Hébergé sur",
        "Perform Script on Server…" => "Exécuter le script sur le serveur…",
        "Refresh from Server" => "Actualiser depuis le serveur",
        "Script:" => "Script :",
        "Parameter:" => "Paramètre :",
        "Perform" => "Exécuter",
        "Close" => "Fermer",
        "Result:" => "Résultat :",
        "Error:" => "Erreur :",
        "Changes not saved on the server" => "Modifications non enregistrées sur le serveur",
        "certificate not checked" => "certificat non vérifié",
        "not available for a file opened through the Data API" => {
            "n'est pas disponible pour un fichier ouvert par la Data API"
        }
        "only the first records were loaded" => {
            "seuls les premiers enregistrements ont été chargés"
        }
        "Opening" => "Ouverture de",
        "records loaded" => "enregistrements chargés",
        "Log In Again" => "Se reconnecter",
        "Send Again" => "Envoyer à nouveau",
        "Changes that could not be saved on the server will be lost on this layout." => {
            "Les modifications non enregistrées sur le serveur seront perdues sur ce modèle."
        }
        "Refresh and Discard" => "Actualiser et abandonner",
        "The server did not confirm this new record:" => {
            "Le serveur n'a pas confirmé ce nouvel enregistrement :"
        }
        "Records added on the server since then. Is it one of them?" => {
            "Enregistrements ajoutés depuis sur le serveur. Est-ce l'un d'eux ?"
        }
        "This One" => "Celui-ci",
        "None of Them: Create It" => "Aucun : le créer",
        "Later" => "Plus tard",
        "(empty record)" => "(enregistrement vide)",
        _ => key,
    }
}

/// The Open Remote dialog.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Dialog {
    host: String,
    database: String,
    account: String,
    password: String,
    insecure: bool,
    error: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
/// Perform Script on Server: script list, chosen script, parameter, result.
#[derive(Default)]
struct RunDialog {
    scripts: Vec<String>,
    script: String,
    param: String,
    result: Option<String>,
}

/// Login and loading running on another thread, with their progress.
#[cfg(not(target_arch = "wasm32"))]
struct Opening {
    rx: std::sync::mpsc::Receiver<remote::Result<(remote::source::Remote, engine::Database)>>,
    /// Records loaded so far.
    loaded: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    database: String,
    insecure: bool,
}

#[derive(Default)]
pub(crate) struct State {
    #[cfg(not(target_arch = "wasm32"))]
    dialog: Option<Dialog>,
    #[cfg(not(target_arch = "wasm32"))]
    opening: Option<Opening>,
    #[cfg(not(target_arch = "wasm32"))]
    run: Option<RunDialog>,
    #[cfg(not(target_arch = "wasm32"))]
    session: Option<Session>,
    /// The dialog logs in again to the open file, whose session expired.
    #[cfg(not(target_arch = "wasm32"))]
    renew: bool,
}

/// What [`App::remote_command`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteCommand {
    Open,
    RunScript,
    Refresh,
}

impl State {
    #[cfg(not(target_arch = "wasm32"))]
    fn hosted(&self) -> bool {
        self.session.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    fn hosted(&self) -> bool {
        false
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Session {
    remote: remote::source::Remote,
    insecure: bool,
    /// The account name, to log in again.
    account: String,
    /// Data as of the last sync (or load), whether it all went or not.
    synced: u64,
    /// Errors of the last sync, shown until the next one: with any, there
    /// are edits the server does not have. They are sent again with the
    /// next edit, by Save, and as the file closes.
    errors: Vec<String>,
    /// The error of the last reading (a refresh, a container).
    notice: Option<String>,
    /// The table whose records could not be read again: not retried at
    /// each frame.
    unread: Option<u32>,
    /// The user is asked about the new records the server did not confirm.
    ask_new: bool,
    /// The user is asked whether to refresh and drop what was not sent.
    ask_discard: bool,
    /// Records whose containers were downloaded (table, record).
    fetched: std::collections::BTreeSet<(u32, usize)>,
}

impl App {
    /// Whether the open file is hosted (opened through the Data API).
    pub(crate) fn hosted(&self) -> bool {
        self.remote.hosted()
    }

    /// Refuses `what` for a hosted file, with a message. True if refused.
    pub(crate) fn remote_refuses(&mut self, what: &str) -> bool {
        if !self.hosted() {
            return false;
        }
        self.messages.push((
            String::new(),
            format!(
                "{what}: {}.",
                t("not available for a file opened through the Data API")
            ),
        ));
        true
    }

    /// File › Hosts: Show Hosts… (a host to open a file from), and for a
    /// hosted file Perform Script on Server… and Refresh from Server.
    /// Nothing in the browser (no sockets).
    pub(crate) fn remote_command(&mut self, c: RemoteCommand) {
        #[cfg(not(target_arch = "wasm32"))]
        match c {
            RemoteCommand::Open => {
                self.remote.renew = false;
                self.remote.dialog = Some(Dialog {
                    host: "https://".into(),
                    ..Default::default()
                });
            }
            RemoteCommand::RunScript => self.open_run_dialog(),
            RemoteCommand::Refresh => self.remote_refresh(),
        }
        #[cfg(target_arch = "wasm32")]
        let _ = c;
    }

    /// Saving a hosted file: commit the record and send the changes.
    /// True when the file is hosted (nothing is written locally).
    pub(crate) fn remote_save(&mut self) -> bool {
        if !self.hosted() {
            return false;
        }
        let ok = self.commit_record();
        if self.or_later(ok, |a| {
            a.remote_save();
        }) {
            self.remote_flush();
        }
        true
    }

    /// Sends what a hosted file still has to send (its last edits, those
    /// that failed before); `dirty` says whether anything is left.
    pub(crate) fn remote_flush(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.remote_sync(true);
    }

    /// Each frame: the dialogs, the "Hosted on" bar, and changes committed
    /// since the last frame sent to the server.
    pub(crate) fn remote_frame(&mut self, ui: &mut egui::Ui) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ctx = ui.ctx().clone();
            self.open_remote_ui(&ctx);
            if self.remote.dialog.is_none() {
                self.run_dialog_ui(&ctx);
                self.discard_ui(&ctx);
                self.new_record_ui(&ctx);
            }
            if self.editing.is_none() && self.remote_sync(false) {
                self.freshen();
            }
            self.fetch_containers();
            if let Some(s) = &self.remote.session {
                let host = s.remote.client.target.host.clone();
                let insecure = s.insecure;
                let errors = s.errors.clone();
                let notice = s.notice.clone();
                let mut again = false;
                let truncated = s.remote.layouts.iter().any(|l| l.truncated);
                egui::Panel::bottom("remote_status").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{} {host}", t("Hosted on")));
                        if insecure {
                            ui.colored_label(
                                egui::Color32::from_rgb(190, 90, 0),
                                t("certificate not checked"),
                            )
                            .on_hover_text(remote::INSECURE_WARNING);
                        }
                        if truncated {
                            ui.label(format!("({})", t("only the first records were loaded")));
                        }
                    });
                    for e in &errors {
                        ui.colored_label(
                            egui::Color32::RED,
                            format!("{}: {e}", t("Changes not saved on the server")),
                        );
                    }
                    again = !errors.is_empty() && ui.button(t("Send Again")).clicked();
                    if let Some(e) = notice {
                        ui.colored_label(egui::Color32::RED, e);
                    }
                });
                if again {
                    self.remote_save();
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = ui;
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    fn open_remote_ui(&mut self, ctx: &egui::Context) {
        if self.remote.opening.is_some() {
            return self.opening_ui(ctx);
        }
        // The question of the close comes first.
        if self.ask_close {
            return;
        }
        let renew = self.remote.renew;
        let Some(d) = self.remote.dialog.as_mut() else {
            return;
        };
        let (mut submit, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::NULL.with("open_remote")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(t(match renew {
                true => "Log In Again",
                false => "Open Remote File",
            }));
            egui::Grid::new("remote_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, v, id) in [
                        ("Host (https://…):", &mut d.host, "remote_host"),
                        ("Database:", &mut d.database, "remote_db"),
                        ("Account Name:", &mut d.account, "remote_account"),
                    ] {
                        let lab = ui.label(t(label));
                        ui.add_enabled(!renew, egui::TextEdit::singleline(v).id_salt(id))
                            .labelled_by(lab.id);
                        ui.end_row();
                    }
                    let lab = ui.label(t("Password:"));
                    let r = ui
                        .add(
                            egui::TextEdit::singleline(&mut d.password)
                                .password(true)
                                .id_salt("remote_password"),
                        )
                        .labelled_by(lab.id);
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    ui.end_row();
                });
            ui.add_enabled_ui(!renew, |ui| {
                ui.checkbox(&mut d.insecure, t("Accept a self-signed certificate"));
            });
            if d.insecure {
                ui.colored_label(
                    egui::Color32::from_rgb(190, 90, 0),
                    remote::INSECURE_WARNING,
                );
            }
            if let Some(e) = &d.error {
                ui.colored_label(egui::Color32::RED, e);
            }
            ui.horizontal(|ui| {
                if ui.button(t("Cancel")).clicked() {
                    cancel = true;
                }
                if ui.button(t("Open")).clicked() {
                    submit = true;
                }
            });
        });
        if cancel {
            self.remote.dialog = None;
            return;
        }
        if !submit {
            return;
        }
        if renew {
            return self.log_in_again();
        }
        // Login and loading run on another thread: the window stays
        // responsive and shows the records loaded so far.
        let target = remote::Target {
            host: d.host.trim().trim_end_matches('/').to_string(),
            database: d.database.trim().to_string(),
        };
        let options = remote::Options {
            insecure: d.insecure,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let loaded = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = loaded.clone();
        let account = d.account.trim().to_string();
        let password = std::mem::take(&mut d.password);
        let database = target.database.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let r = remote::Client::login(&target, &account, &password, options)
                .and_then(|c| remote::source::Remote::open_counting(c, &count));
            let _ = tx.send(r);
            repaint.request_repaint();
        });
        self.remote.opening = Some(Opening {
            rx,
            loaded,
            database,
            insecure: options.insecure,
        });
    }

    /// While the file opens: a spinner, the records loaded, Cancel; then
    /// the file, or the error in the dialog.
    fn opening_ui(&mut self, ctx: &egui::Context) {
        let Some(op) = self.remote.opening.as_ref() else {
            return;
        };
        let result = match op.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                let n = op.loaded.load(std::sync::atomic::Ordering::Relaxed);
                let mut cancel = false;
                egui::Modal::new(egui::Id::NULL.with("remote_opening")).show(ctx, |ui| {
                    ui.set_min_width(320.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("{} {}…", t("Opening"), i18n::quoted(&op.database)));
                    });
                    ui.label(format!("{n} {}", t("records loaded")));
                    if ui.button(t("Cancel")).clicked() {
                        cancel = true;
                    }
                });
                if cancel {
                    // The thread finishes alone; its result is dropped.
                    self.remote.opening = None;
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(remote::Error::Protocol("the login thread stopped".into()))
            }
        };
        let Some(op) = self.remote.opening.take() else {
            return;
        };
        match result {
            Ok((remote, db)) => {
                let file = match fmp12::schema_edit::new_file("Remote")
                    .map_err(|e| e.to_string())
                    .and_then(|b| fmp12::File::from_bytes(b).map_err(|e| e.to_string()))
                {
                    Ok(f) => f,
                    Err(e) => {
                        if let Some(d) = self.remote.dialog.as_mut() {
                            d.error = Some(e);
                        }
                        return;
                    }
                };
                let synced = crate::data_fingerprint(&db);
                let account = self.remote.dialog.take().map(|d| d.account);
                let session = Session {
                    remote,
                    insecure: op.insecure,
                    account: account.unwrap_or_default(),
                    synced,
                    errors: Vec::new(),
                    notice: None,
                    unread: None,
                    ask_new: false,
                    ask_discard: false,
                    fetched: Default::default(),
                };
                let open = move |a: &mut App| {
                    a.opened(op.database, db, file);
                    // A hosted file's scripts run on the server only.
                    a.engine = None;
                    a.remote.session = Some(session);
                };
                // A file is open here: it stays, as with File › Open.
                if self.busy() {
                    self.open_other(open);
                } else {
                    open(self);
                }
            }
            Err(e) => {
                if let Some(d) = self.remote.dialog.as_mut() {
                    d.error = Some(e.to_string());
                }
            }
        }
    }

    /// The current record's containers, downloaded once when it is shown.
    fn fetch_containers(&mut self) {
        let (Some(t), Some(r)) = (self.table(), self.current_record()) else {
            return;
        };
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.doc.as_mut()) else {
            return;
        };
        if !s.fetched.insert((t, r)) {
            return;
        }
        match s.remote.fetch_containers(&mut d.db, t, r) {
            Ok(0) => {}
            Ok(_) => s.synced = d.related_cache.fingerprint(&d.db),
            Err(e) => self.read_failed(&e),
        }
    }

    /// Sends committed changes when the data differs from what was last
    /// sent; `again`: also what failed then. True when the server has
    /// everything.
    fn remote_sync(&mut self, again: bool) -> bool {
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.doc.as_mut()) else {
            return true;
        };
        let changed = d.related_cache.fingerprint(&d.db) != s.synced;
        if changed || again && !s.errors.is_empty() {
            let errors = s.remote.sync(&mut d.db);
            s.synced = d.related_cache.fingerprint(&d.db);
            s.errors = errors.iter().map(|e| e.to_string()).collect();
            s.ask_new = s.remote.doubts().next().is_some();
            s.ask_discard &= !s.errors.is_empty();
            s.unread = None;
            s.notice = None;
            s.fetched.clear();
            if errors.iter().any(|e| e.kind() == remote::Kind::Expired) {
                self.ask_login_again();
            }
        }
        let all = (self.remote.session.as_ref()).is_none_or(|s| s.errors.is_empty());
        self.dirty = !all;
        all
    }

    /// The records of the layout shown, written since they were loaded, as
    /// the server has them now.
    fn freshen(&mut self) {
        let Some(t) = self.table() else { return };
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.doc.as_mut()) else {
            return;
        };
        if s.unread == Some(t) || !s.remote.stale(t) {
            return;
        }
        let ids = |db: &engine::Database| -> Vec<u32> {
            let records = db.table(t).map(|t| t.records.iter().map(|r| r.id));
            records.into_iter().flatten().collect()
        };
        let was = ids(&d.db);
        let r = s.remote.freshen(&mut d.db, t);
        let now = ids(&d.db);
        s.synced = d.related_cache.fingerprint(&d.db);
        s.fetched.clear();
        if r.is_err() {
            s.unread = Some(t);
        }
        if was != now {
            self.found_moved(t, &script::Moved::new(&was, &now));
        }
        if let Err(e) = r {
            self.read_failed(&e);
        }
    }

    fn read_failed(&mut self, e: &remote::Error) {
        if let Some(s) = self.remote.session.as_mut() {
            s.notice = Some(e.to_string());
        }
        if e.kind() == remote::Kind::Expired {
            self.ask_login_again();
        }
    }

    /// The session expired: the dialog, on the same file and account (the
    /// password is not kept).
    fn ask_login_again(&mut self) {
        let Some(s) = self.remote.session.as_ref() else {
            return;
        };
        let target = &s.remote.client.target;
        self.remote.renew = true;
        self.remote.dialog = Some(Dialog {
            host: target.host.clone(),
            database: target.database.clone(),
            account: s.account.clone(),
            password: String::new(),
            insecure: s.insecure,
            error: None,
        });
    }

    /// The dialog's password opens a new session for the open file, and
    /// what waited is sent.
    // ponytail: on the UI's thread, as the sync that follows.
    fn log_in_again(&mut self) {
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.remote.dialog.as_mut()) else {
            return;
        };
        let password = std::mem::take(&mut d.password);
        let options = remote::Options {
            insecure: s.insecure,
        };
        match remote::Client::login(&s.remote.client.target, &s.account, &password, options) {
            Ok(c) => {
                s.remote.client = c;
                s.notice = None;
                s.unread = None;
                s.fetched.clear();
                self.remote.dialog = None;
                self.remote_save();
            }
            Err(e) => d.error = Some(e.to_string()),
        }
    }

    /// Reloads the current layout's records (other users' changes, or
    /// after a conflict). What the server did not take is dropped only
    /// once the user says so.
    fn remote_refresh(&mut self) {
        if !self.commit_then(Self::remote_refresh) {
            return;
        }
        if self.remote_sync(true) {
            self.remote_reload();
        } else if let Some(s) = self.remote.session.as_mut() {
            s.ask_discard = true;
        }
    }

    fn remote_reload(&mut self) {
        let Some(t) = self.table() else { return };
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.doc.as_mut()) else {
            return;
        };
        match s.remote.refresh(&mut d.db, t) {
            Ok(()) => {
                s.notice = None;
                s.synced = d.related_cache.fingerprint(&d.db);
                s.fetched.clear();
                if let Some(o) = self.occ() {
                    self.found.remove(&o);
                    self.sorted.remove(&o);
                    self.current.insert(o, 0);
                }
                // What other layouts still have to send.
                self.remote_sync(true);
            }
            Err(e) => self.read_failed(&e),
        }
    }

    /// Refresh from Server with edits the server did not take.
    fn discard_ui(&mut self, ctx: &egui::Context) {
        let Some(s) = self.remote.session.as_mut().filter(|s| s.ask_discard) else {
            return;
        };
        let mut discard = false;
        egui::Modal::new(egui::Id::NULL.with("remote_discard")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(t(
                "Changes that could not be saved on the server will be lost on this layout.",
            ));
            for e in &s.errors {
                ui.label(e);
            }
            ui.horizontal(|ui| {
                if ui.button(t("Cancel")).clicked() {
                    s.ask_discard = false;
                }
                discard = ui.button(t("Refresh and Discard")).clicked();
            });
        });
        if discard {
            s.ask_discard = false;
            self.remote_reload();
        }
    }

    /// A new record whose creation got no answer, and those added on the
    /// server since: the user says whether it is one of them.
    fn new_record_ui(&mut self, ctx: &egui::Context) {
        if self.ask_close {
            return;
        }
        let (Some(s), Some(d)) = (self.remote.session.as_mut(), self.doc.as_mut()) else {
            return;
        };
        if !s.ask_new || s.ask_discard {
            return;
        }
        let Some((table, id, found)) = s.remote.doubts().next() else {
            s.ask_new = false;
            return;
        };
        // ponytail: the values cut at one line's length.
        let line = |values: Vec<(&str, &str)>| -> String {
            let shown = values.into_iter().filter(|(_, v)| !v.is_empty());
            let all: Vec<String> = shown.map(|(k, v)| format!("{k}: {v}")).collect();
            match all.is_empty() {
                true => t("(empty record)").to_string(),
                false => all.join(", ").chars().take(120).collect(),
            }
        };
        let mine = d.db.table(table).map(|t| {
            let r = t.records.iter().find(|r| r.id == id);
            let name = |f: &u32| t.field(*f).map_or("", |f| f.name.as_str());
            let values = r.into_iter().flat_map(|r| &r.values);
            let shown = values.map(|(f, v)| (name(f), v.as_str()));
            line(shown.filter(|(n, _)| !n.starts_with("__")).collect())
        });
        let mut answer = None;
        egui::Modal::new(egui::Id::NULL.with("remote_new")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(t("The server did not confirm this new record:"));
            ui.strong(mine.unwrap_or_default());
            ui.label(t(
                "Records added on the server since then. Is it one of them?",
            ));
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for r in found.iter().rev() {
                        ui.horizontal(|ui| {
                            if ui.button(t("This One")).clicked() {
                                answer = Some(Some(r.id));
                            }
                            let values = r.fields.iter().map(|(k, v)| (k.as_str(), v.as_str()));
                            ui.label(line(values.collect()));
                        });
                    }
                });
            ui.horizontal(|ui| {
                if ui.button(t("None of Them: Create It")).clicked() {
                    answer = Some(None);
                }
                if ui.button(t("Later")).clicked() {
                    s.ask_new = false;
                }
            });
        });
        if let Some(found) = answer {
            s.remote.settle(&mut d.db, table, id, found);
            self.remote_sync(true);
        }
    }

    fn open_run_dialog(&mut self) {
        let Some(s) = self.remote.session.as_ref() else {
            return;
        };
        match s.remote.client.scripts() {
            Ok(scripts) => {
                self.remote.run = Some(RunDialog {
                    script: scripts.first().cloned().unwrap_or_default(),
                    scripts,
                    ..Default::default()
                })
            }
            Err(e) if e.kind() == remote::Kind::Expired => self.read_failed(&e),
            Err(e) => self.messages.push((String::new(), e.to_string())),
        }
    }

    /// Perform Script on Server: runs in the context of the current
    /// layout; shows the script's result or error, then reloads the
    /// layout's records (the script may have changed them).
    fn run_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(r) = self.remote.run.as_mut() else {
            return;
        };
        let (mut perform, mut close) = (false, false);
        egui::Modal::new(egui::Id::NULL.with("remote_run")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(t("Perform Script on Server…").trim_end_matches('…'));
            egui::Grid::new("remote_run_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(t("Script:"));
                    egui::ComboBox::from_id_salt("remote_script")
                        .selected_text(r.script.clone())
                        .show_ui(ui, |ui| {
                            for s in &r.scripts {
                                ui.selectable_value(&mut r.script, s.clone(), s);
                            }
                        });
                    ui.end_row();
                    let lab = ui.label(t("Parameter:"));
                    ui.add(egui::TextEdit::singleline(&mut r.param).id_salt("remote_param"))
                        .labelled_by(lab.id);
                    ui.end_row();
                });
            if let Some(res) = &r.result {
                ui.label(res);
            }
            ui.horizontal(|ui| {
                if ui.button(t("Close")).clicked() {
                    close = true;
                }
                if ui
                    .add_enabled(!r.script.is_empty(), egui::Button::new(t("Perform")))
                    .clicked()
                {
                    perform = true;
                }
            });
        });
        if close {
            self.remote.run = None;
            return;
        }
        if perform {
            self.perform_on_server();
        }
    }

    /// Runs the dialog's script, once the server has every edit made here
    /// (the script may read them, or change the same records).
    fn perform_on_server(&mut self) {
        if !self.commit_then(Self::perform_on_server) {
            return;
        }
        if !self.remote_sync(true) {
            if let (Some(s), Some(r)) = (self.remote.session.as_ref(), self.remote.run.as_mut()) {
                let why = s.errors.join("\n");
                r.result = Some(format!("{}: {why}", t("Changes not saved on the server")));
            }
            return;
        }
        let layout = self
            .doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map(|l| l.name.clone())
            .unwrap_or_default();
        let (Some(s), Some(r)) = (self.remote.session.as_ref(), self.remote.run.as_mut()) else {
            return;
        };
        let param = (!r.param.is_empty()).then_some(r.param.as_str());
        r.result = Some(
            match s.remote.client.run_script(&layout, &r.script, param) {
                Ok(x) if x.error == 0 => {
                    format!("{} {}", t("Result:"), x.result.unwrap_or_default())
                }
                Ok(x) => format!(
                    "{} {} {}",
                    t("Error:"),
                    x.error,
                    x.result.unwrap_or_default()
                ),
                Err(e) => format!("{} {e}", t("Error:")),
            },
        );
        self.remote_refresh();
    }
}

/// The app on the hosted test file of the FileMaker Server VM
/// (`tools/oracle/remote_fixture.sh`); skipped unless `BASECRAFT_FMS_URL`,
/// `BASECRAFT_FMS_ACCOUNT` and `BASECRAFT_FMS_PASSWORD` are set
/// (`BASECRAFT_FMS_INSECURE=1` for its self-signed certificate).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;

    /// Runs frames until the login thread is done.
    fn wait_open(h: &mut Harness<'static, App>) {
        for _ in 0..400 {
            h.run_steps(1);
            if h.state().remote.opening.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        h.run_steps(3);
    }

    /// Serves canned Data API replies (method, path prefix, body) on
    /// 127.0.0.1 (plain HTTP is allowed there only).
    fn serve(routes: Vec<(&'static str, &'static str, String)>) -> String {
        use std::io::{BufRead, BufReader, Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                // A little latency: the window must stay responsive.
                std::thread::sleep(std::time::Duration::from_millis(30));
                let reply = routes
                    .iter()
                    .find(|(m, p, _)| *m == method && path.starts_with(p))
                    .map_or("{}".to_string(), |(_, _, b)| b.clone());
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                s.write_all(head.as_bytes()).unwrap();
            }
        });
        url
    }

    fn ok(response: &str) -> String {
        format!(r#"{{"response":{response},"messages":[{{"code":"0","message":"OK"}}]}}"#)
    }

    /// Open Remote against a mock Data API: login and loading on another
    /// thread (the spinner shows meanwhile), then the related field, the
    /// value list as a pop-up menu and the portal's rows in Browse mode.
    #[test]
    fn open_remote_mock_portal_value_list() {
        let db = "/fmi/data/vLatest/databases/Shop";
        let records = ok(
            r#"{"dataInfo":{"totalRecordCount":2,"foundCount":2,"returnedCount":2},"data":[{"fieldData":{"Name":"Ada","City":"London","Orders::Total":12},"portalData":{"Orders":[{"recordId":"7","Orders::Item":"Pen","Orders::Total":12,"modId":"0"},{"recordId":"8","Orders::Item":"Ink","Orders::Total":5,"modId":"0"}]},"recordId":"1","modId":"0"},{"fieldData":{"Name":"Grace","City":"Paris","Orders::Total":""},"portalData":{"Orders":[]},"recordId":"2","modId":"0"}]}"#,
        );
        let meta = ok(
            r#"{"fieldMetaData":[{"name":"Name","type":"normal","displayType":"editText","result":"text","global":false,"maxRepeat":1},{"name":"City","type":"normal","displayType":"popupMenu","result":"text","valueList":"Cities","global":false,"maxRepeat":1},{"name":"Orders::Total","type":"normal","displayType":"editText","result":"number","global":false,"maxRepeat":1}],"portalMetaData":{"Orders":[{"name":"Orders::Item","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Orders::Total","type":"normal","result":"number","global":false,"maxRepeat":1}]},"valueLists":[{"name":"Cities","type":"customList","values":[{"displayValue":"London","value":"London"},{"displayValue":"Paris","value":"Paris"}]}]}"#,
        );
        let routes = vec![
            (
                "POST",
                "/fmi/data/vLatest/databases/Shop/sessions",
                ok(r#"{"token":"t"}"#),
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts/Clients/records",
                records,
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts/Clients",
                meta,
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts",
                ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
            ),
        ];
        let _ = db;
        let url = serve(routes);
        let mut app = App::default();
        app.remote.dialog = Some(Dialog {
            host: url,
            database: "Shop".into(),
            account: "api".into(),
            password: "pw".into(),
            insecure: false,
            error: None,
        });
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        h.get_by_label(t("Open")).click();
        h.run_steps(1);
        // Still loading: the window draws the progress.
        assert!(h.state().remote.opening.is_some());
        crate::ui_tests::shot(&mut h, "m4_remote_opening");
        wait_open(&mut h);
        assert!(
            h.state().hosted(),
            "{:?}",
            h.state()
                .remote
                .dialog
                .as_ref()
                .and_then(|d| d.error.clone())
        );
        crate::ui_tests::shot(&mut h, "m4_remote_portal");
        // The City pop-up menu, the portal's rows on screen.
        assert!(
            h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .any(|n| format!("{n:?}").contains("London"))
        );
        let shown: Vec<String> = h
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .map(|n| format!("{n:?}"))
            .collect();
        for v in ["\"Ada\"", "\"12\"", "\"Pen\"", "\"Ink\"", "\"5\""] {
            assert!(shown.iter().any(|s| s.contains(v)), "{v} not shown");
        }
        // The related field and the portal's take no typing: the server
        // would not get it.
        for v in ["12", "Pen"] {
            use egui_kittest::kittest::NodeT;
            let at = h
                .get_all_by_role(egui::accesskit::Role::TextInput)
                .find(|n| n.accesskit_node().value().as_deref() == Some(v))
                .unwrap()
                .rect()
                .center();
            crate::journey_tests::press(&mut h, at);
            h.run_steps(2);
            h.event(egui::Event::Text("99".into()));
            h.run_steps(3);
            let tables = &h.state().doc.as_ref().unwrap().db.tables;
            let mut all = tables.iter().flat_map(|t| t.records.iter());
            assert!(!all.any(|r| r.values.values().any(|x| x.contains("99"))));
        }
    }

    type Routes = std::sync::Arc<std::sync::Mutex<Vec<(&'static str, &'static str, u16, String)>>>;
    type Log = std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>;

    /// [`serve`] with the status of each reply; returns the requests it
    /// got too (method, path, body).
    fn serve_logged(routes: Routes) -> (String, Log) {
        use std::io::{BufRead, BufReader, Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let log = Log::default();
        let seen = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let body = String::from_utf8_lossy(&body).into_owned();
                seen.lock()
                    .unwrap()
                    .push((method.clone(), path.clone(), body));
                let (status, reply) = routes
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(m, p, _, _)| *m == method && path.starts_with(p))
                    .map_or((200, "{}".to_string()), |(_, _, s, b)| (*s, b.clone()));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                s.write_all(head.as_bytes()).unwrap();
            }
        });
        (url, log)
    }

    /// The hosted file Shop open: one layout, Clients, with the text
    /// fields Name and City and the record Ada of London. `patch`: the
    /// server's reply to an edit of that record.
    fn hosted_shop(patch: (u16, String)) -> (Harness<'static, App>, Log) {
        let (h, log, _) = hosted_shop_from(App::default(), patch);
        (h, log)
    }

    /// [`hosted_shop`], opened from `app` (which may have a file open).
    fn hosted_shop_from(
        mut app: App,
        patch: (u16, String),
    ) -> (Harness<'static, App>, Log, Routes) {
        let records = ok(
            r#"{"dataInfo":{"totalRecordCount":1,"foundCount":1,"returnedCount":1},"data":[{"fieldData":{"Name":"Ada","City":"London"},"portalData":{},"recordId":"1","modId":"0"}]}"#,
        );
        let meta = ok(
            r#"{"fieldMetaData":[{"name":"Name","type":"normal","displayType":"editText","result":"text","global":false,"maxRepeat":1},{"name":"City","type":"normal","displayType":"editText","result":"text","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
        );
        let routes = Routes::new(std::sync::Mutex::new(vec![
            (
                "POST",
                "/fmi/data/vLatest/databases/Shop/sessions",
                200,
                ok(r#"{"token":"t"}"#),
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts/Clients/records",
                200,
                records,
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts/Clients",
                200,
                meta,
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/Shop/layouts",
                200,
                ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
            ),
            (
                "PATCH",
                "/fmi/data/vLatest/databases/Shop/layouts/Clients/records/1",
                patch.0,
                patch.1,
            ),
        ]));
        let (url, log) = serve_logged(routes.clone());
        app.remote.dialog = Some(Dialog {
            host: url,
            database: "Shop".into(),
            account: "api".into(),
            password: "test123".into(),
            insecure: false,
            error: None,
        });
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        h.get_by_label(t("Open")).click();
        wait_open(&mut h);
        let a = h.state();
        assert!(a.hosted() || a.others.iter().any(App::hosted));
        (h, log, routes)
    }

    /// A click in the field showing `value`, then `text` typed over it;
    /// the field is not left.
    fn type_over(h: &mut Harness<'static, App>, value: &str, text: &str) {
        use egui_kittest::kittest::NodeT;
        let at = h
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .find(|n| n.accesskit_node().value().as_deref() == Some(value))
            .unwrap()
            .rect()
            .center();
        crate::journey_tests::press(h, at);
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text(text.into()));
        h.run_steps(3);
        assert!(h.state().editing.is_some(), "the record is open");
    }

    /// The edits the server got, as sent.
    fn patches(log: &Log) -> Vec<String> {
        let all = log.lock().unwrap();
        let patch = all.iter().filter(|(m, ..)| m == "PATCH");
        patch.map(|(_, _, b)| b.clone()).collect()
    }

    /// Open Remote with a new file open that was never saved: the hosted
    /// file opens in a window of its own, as a file opened from the disk
    /// does, and the first file stays open.
    #[test]
    fn opening_a_hosted_file_keeps_the_file_already_open() {
        let names = |a: &App| -> Vec<String> {
            let all = std::iter::once(a).chain(&a.others);
            all.filter_map(|a| Some(a.doc.as_ref()?.name.clone()))
                .collect()
        };
        // From the disk: both stay.
        let new = || fmp12::schema_edit::new_file("Notes").unwrap();
        let mut app = App::default();
        app.open_more("Local".into(), new());
        app.open_more("Second".into(), new());
        assert_eq!(names(&app), ["Local", "Second"]);
        // From a host.
        let mut app = App::default();
        app.open_more("Local".into(), new());
        assert!(app.doc.as_ref().unwrap().path.is_none(), "never saved");
        let (h, ..) = hosted_shop_from(app, (200, "{}".into()));
        let mut open = names(h.state());
        open.sort();
        assert_eq!(open, ["Local", "Shop"], "the files open after Open Remote");
    }

    /// Ctrl+W on a hosted file while a field is being typed in: the edit
    /// is sent to the server before the file closes, as one committed
    /// before is.
    #[test]
    fn closing_a_hosted_file_sends_the_open_record() {
        let (mut h, log) = hosted_shop((200, ok(r#"{"modId":"1"}"#)));
        // Committed, then a frame: sent.
        type_over(&mut h, "Ada", "Bea");
        assert!(h.state_mut().commit_then(|_| {}));
        h.run_steps(3);
        assert_eq!(
            patches(&log),
            [r#"{"fieldData":{"Name":"Bea"},"modId":"0"}"#],
            "an edit committed before the close"
        );
        // Typed, and the window closed from the field.
        type_over(&mut h, "Bea", "Cy");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        h.run_steps(4);
        assert!(h.state().doc.is_none(), "the file is closed, no question");
        assert_eq!(
            patches(&log).get(1).map(String::as_str),
            Some(r#"{"fieldData":{"Name":"Cy"},"modId":"1"}"#),
            "the edit typed before Ctrl+W, as the server got it"
        );
    }

    /// The server says the session expired (952) when an edit is sent:
    /// the app logs in again by itself or asks for it, and the edit is
    /// not given up.
    #[test]
    fn an_expired_session_can_be_renewed() {
        let expired = r#"{"messages":[{"code":"952","message":"Invalid FileMaker Data API token (*)"}],"response":{}}"#;
        let (mut h, log, routes) = hosted_shop_from(App::default(), (401, expired.into()));
        type_over(&mut h, "Ada", "Bea");
        assert!(h.state_mut().commit_then(|_| {}));
        h.run_steps(6);
        let errors = h.state().remote.session.as_ref().unwrap().errors.clone();
        let said = |e: &String| e.starts_with("The session expired: log in again.");
        assert!(errors.len() == 1 && said(&errors[0]), "shown: {errors:?}");
        let logins = || {
            let all = log.lock().unwrap();
            let login =
                |(m, p, _): &&(String, String, String)| m == "POST" && p.ends_with("/sessions");
            all.iter().filter(login).count()
        };
        // The password is asked for, the edit waits.
        h.get_by_label(t("Log In Again"));
        assert_eq!((logins(), patches(&log).len()), (1, 1));
        let patched = ok(r#"{"modId":"1"}"#);
        let path = "/fmi/data/vLatest/databases/Shop/layouts/Clients/records/1";
        (routes.lock().unwrap()).insert(0, ("PATCH", path, 200, patched));
        h.state_mut().remote.dialog.as_mut().unwrap().password = "test123".into();
        h.get_by_label(t("Open")).click();
        h.run_steps(4);
        assert!(h.state().remote.dialog.is_none());
        assert_eq!((logins(), patches(&log).len()), (2, 2));
        assert_eq!(patches(&log)[0], patches(&log)[1]);
        assert!(h.state().remote.session.as_ref().unwrap().errors.is_empty());
        assert!(!h.state().dirty);
    }

    /// Logging in again refused by the user: not asked for at each frame,
    /// nor is the edit sent again by itself; the next one asks again.
    #[test]
    fn logging_in_again_can_be_put_off() {
        let expired = r#"{"messages":[{"code":"952","message":"Invalid FileMaker Data API token (*)"}],"response":{}}"#;
        let (mut h, log, _) = hosted_shop_from(App::default(), (401, expired.into()));
        type_over(&mut h, "Ada", "Bea");
        assert!(h.state_mut().commit_then(|_| {}));
        h.run_steps(6);
        h.get_by_label(t("Cancel")).click();
        h.run_steps(3);
        let sent = log.lock().unwrap().len();
        h.run_steps(20);
        assert!(h.state().remote.dialog.is_none());
        assert_eq!(log.lock().unwrap().len(), sent);
        assert!(h.state().dirty, "the edit waits");
        type_over(&mut h, "Bea", "Cleo");
        assert!(h.state_mut().commit_then(|_| {}));
        h.run_steps(6);
        assert!(h.state().remote.dialog.is_some());
        assert_eq!(patches(&log).len(), 2);
    }

    #[test]
    fn open_remote_browse_edit_refuse() {
        let (Ok(url), Ok(account), Ok(password)) = (
            std::env::var("BASECRAFT_FMS_URL"),
            std::env::var("BASECRAFT_FMS_ACCOUNT"),
            std::env::var("BASECRAFT_FMS_PASSWORD"),
        ) else {
            eprintln!("BASECRAFT_FMS_URL/ACCOUNT/PASSWORD not set: skipped");
            return;
        };
        let insecure = std::env::var("BASECRAFT_FMS_INSECURE").is_ok_and(|v| v == "1");
        let mut app = App::default();
        app.remote.dialog = Some(Dialog {
            host: url.clone(),
            database: "BCRemote".into(),
            account: account.clone(),
            password: password.clone(),
            insecure,
            error: None,
        });
        let mut h = Harness::builder()
            .with_size([1000.0, 700.0])
            .with_accessibility_check(false)
            // The status toolbar's arrows come from the system's fonts.
            .with_context_setup(|ctx| {
                ctx.add_font_provider(std::sync::Arc::new(
                    egui_system_font_provider::SystemFontProvider::new(),
                ));
            })
            .build_eframe(move |_| app);
        h.run_steps(2);
        h.get_by_label(t("Open")).click();
        wait_open(&mut h);
        assert!(
            h.state().hosted(),
            "{:?}",
            h.state()
                .remote
                .dialog
                .as_ref()
                .and_then(|d| d.error.clone())
        );
        h.get_by_label_contains(t("Hosted on"));
        if let Some(dir) = std::env::var_os("BASECRAFT_SHOTS") {
            let img = h.render().unwrap();
            img.save(std::path::Path::new(&dir).join("remote_browse.png"))
                .unwrap();
        }
        let d = h.state().doc.as_ref().unwrap();
        assert_eq!(d.name, "BCRemote");
        let t_id =
            d.db.tables
                .iter()
                .find(|t| t.name == "Contacts")
                .unwrap()
                .id;
        assert!(d.db.tables[0].records.len() >= 3);

        // Layout mode is refused with a message.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(2);
        assert_ne!(h.state().mode(), crate::Mode::Layout);
        assert!(
            h.state()
                .messages
                .iter()
                .any(|(_, m)| m.contains(t("not available for a file opened through the Data API")))
        );
        h.state_mut().messages.clear();

        // An edit, committed, reaches the server.
        let stamp = format!("BC {}", std::process::id());
        {
            let app = h.state_mut();
            let d = app.doc.as_mut().unwrap();
            let city = d.db.table(t_id).unwrap().field_by_name("City").unwrap().id;
            let i =
                d.db.table(t_id)
                    .unwrap()
                    .records
                    .iter()
                    .position(|r| r.values.values().any(|v| v == "Linus"));
            d.db.set_values(t_id, i.unwrap(), &[(city, stamp.clone())]);
        }
        h.run_steps(2);
        let target = remote::Target::parse(&format!("{url}/BCRemote")).unwrap();
        let c = remote::Client::login(&target, &account, &password, remote::Options { insecure })
            .unwrap();
        let q = |c: &remote::Client| {
            c.find(
                "Contacts",
                &[remote::FindRequest {
                    criteria: vec![("Name".into(), "==Linus".into())],
                    omit: false,
                }],
                &remote::Query::default(),
            )
            .unwrap()
            .records[0]
                .clone()
        };
        let linus = q(&c);
        assert_eq!(linus.fields["City"], stamp);
        assert!(h.state().remote.session.as_ref().unwrap().errors.is_empty());
        c.edit(
            "Contacts",
            linus.id,
            &[("City".into(), "Helsinki".into())],
            None,
        )
        .unwrap();
    }

    /// Refresh from Server (and Perform Script on Server, which ends with
    /// it) while a field is being typed in: the edit is sent first; when
    /// the server refuses it, the refusal stays on screen after the
    /// records are reloaded.
    #[test]
    fn refresh_keeps_the_error_of_a_refused_edit() {
        let refused = r#"{"messages":[{"code":"306","message":"Record modification ID does not match"}],"response":{}}"#;
        let (mut h, log) = hosted_shop((500, refused.into()));
        type_over(&mut h, "Ada", "Bea");
        h.state_mut().remote_command(RemoteCommand::Refresh);
        h.run_steps(4);
        assert_eq!(patches(&log).len(), 1, "the edit was sent once");
        let errors = h.state().remote.session.as_ref().unwrap().errors.clone();
        let a = h.state();
        let table = a.table().unwrap();
        let name = a.doc.as_ref().unwrap().db.table(table).unwrap().records[0]
            .values
            .values()
            .cloned()
            .collect::<Vec<_>>();
        assert!(
            !errors.is_empty(),
            "the server refused \"Bea\"; the record now holds {name:?} and no error is shown"
        );
        // The edit is dropped only once the user says so.
        assert!(name.contains(&"Bea".to_string()), "{name:?}");
        h.get_by_label(t("Refresh and Discard")).click();
        h.run_steps(4);
        let s = h.state().remote.session.as_ref().unwrap();
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let shown = |h: &Harness<'static, App>, v: &str| {
            use egui_kittest::kittest::NodeT;
            h.get_all_by_role(egui::accesskit::Role::TextInput)
                .any(|n| n.accesskit_node().value().as_deref() == Some(v))
        };
        assert!(shown(&h, "Ada") && !shown(&h, "Bea"));
    }

    /// Perform Script on Server: the edits go first; one the server refuses
    /// keeps the script from running.
    #[test]
    fn a_script_on_the_server_waits_for_the_edits() {
        for (patch, runs) in [
            ((200, ok(r#"{"modId":"1"}"#)), true),
            ((503, "{}".to_string()), false),
        ] {
            let (mut h, log) = hosted_shop(patch);
            type_over(&mut h, "Ada", "Bea");
            h.state_mut().remote.run = Some(RunDialog {
                script: "Echo".into(),
                ..Default::default()
            });
            h.state_mut().perform_on_server();
            let all = log.lock().unwrap();
            let at = |x: &str| all.iter().position(|(m, p, _)| m == x || p.contains(x));
            assert!(at("PATCH").is_some());
            assert_eq!(at("/script/Echo").is_some(), runs);
            assert!(!runs || at("PATCH") < at("/script/Echo"));
        }
    }

    /// The schema is the server's: Manage's dialogs are refused with a
    /// message, and the hosted records stay.
    #[test]
    fn schema_dialogs_are_refused_for_a_hosted_file() {
        let (mut h, _) = hosted_shop((200, "{}".into()));
        let ctx = h.ctx.clone();
        let a = h.state_mut();
        a.open_value_lists(&ctx);
        a.open_manage_database();
        a.open_manage_layouts(&ctx);
        a.open_custom_functions(&ctx);
        a.open_custom_menus(&ctx);
        a.open_data_sources(&ctx);
        a.open_containers();
        a.open_manage_themes();
        a.open_file_options();
        a.open_addons();
        let why = t("not available for a file opened through the Data API");
        assert_eq!(a.messages.len(), 10, "{:?}", a.messages);
        assert!(a.messages.iter().all(|(_, m)| m.contains(why)));
        // Whatever else edits the schema.
        let d = a.doc.as_mut().unwrap();
        let b = d.file.bytes().to_vec();
        assert!(d.db.reload_schema(&mut d.file, b).is_err());
        assert_eq!(d.db.tables[0].records.len(), 1);
    }

    /// Quitting with a hosted file among the other open ones: its edits go
    /// first; those that do not go are asked about.
    #[test]
    fn quitting_sends_the_edits_of_a_hosted_file_behind() {
        for (patch, quits) in [
            ((200, ok(r#"{"modId":"1"}"#)), true),
            ((503, "{}".to_string()), false),
        ] {
            let mut app = App::default();
            app.open_more(
                "Local".into(),
                fmp12::schema_edit::new_file("Notes").unwrap(),
            );
            let (mut h, log, _) = hosted_shop_from(app, patch);
            let a = &mut h.state_mut().others[0];
            let t = a.table().unwrap();
            let d = a.doc.as_mut().unwrap();
            let name = d.db.table(t).unwrap().field_by_name("Name").unwrap().id;
            d.db.set_values(t, 0, &[(name, "Bea".into())]);
            assert_eq!(h.state_mut().quit(), quits);
            assert_eq!(h.state().others[0].ask_close, !quits);
            assert_eq!(patches(&log).len(), 1);
        }
    }

    /// The reply to a new record is lost, and the server has a record more:
    /// the user says it is that one, and no second one is created.
    #[test]
    fn a_new_record_the_server_did_not_confirm_is_asked_about() {
        let (mut h, log, routes) = hosted_shop_from(App::default(), (200, "{}".into()));
        let path = "/fmi/data/vLatest/databases/Shop/layouts/Clients/records";
        (routes.lock().unwrap()).insert(0, ("POST", path, 504, "{}".into()));
        h.state_mut().new_record();
        h.run_steps(4);
        assert_eq!(h.state().remote.session.as_ref().unwrap().errors.len(), 1);
        let two = ok(
            r#"{"dataInfo":{"totalRecordCount":2,"foundCount":2,"returnedCount":2},"data":[{"fieldData":{"Name":"Ada","City":"London"},"portalData":{},"recordId":"1","modId":"0"},{"fieldData":{"Name":"","City":"Oslo"},"portalData":{},"recordId":"2","modId":"0"}]}"#,
        );
        (routes.lock().unwrap()).insert(0, ("GET", path, 200, two));
        h.get_by_label(t("Send Again")).click();
        h.run_steps(4);
        h.get_by_label("City: Oslo");
        h.get_by_label(t("This One")).click();
        h.run_steps(4);
        let s = h.state().remote.session.as_ref().unwrap();
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let posts = |(m, p, _): &&(String, String, String)| m == "POST" && p == path;
        assert_eq!(log.lock().unwrap().iter().filter(posts).count(), 1);
        let d = h.state().doc.as_ref().unwrap();
        let r = &d.db.tables[0].records[1];
        assert!(r.values.values().any(|v| v == "Oslo"), "{r:?}");
    }

    /// An edit the server did not take (a failed request): Save sends it
    /// again, and closing the file does not drop it without a word.
    #[test]
    fn save_sends_again_an_edit_that_failed() {
        let (mut h, log) = hosted_shop((503, "{}".into()));
        type_over(&mut h, "Ada", "Bea");
        assert!(h.state_mut().commit_then(|_| {}));
        h.run_steps(6);
        assert_eq!(patches(&log).len(), 1, "sent once");
        let errors = h.state().remote.session.as_ref().unwrap().errors.clone();
        assert!(!errors.is_empty(), "the failure is shown");
        // File > Save.
        assert!(h.state_mut().remote_save());
        h.run_steps(4);
        let after_save = patches(&log).len();
        // Ctrl+W.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        h.run_steps(4);
        let after_close = patches(&log).len();
        let closed = h.state().doc.is_none();
        assert_eq!(
            (after_save > 1, closed && after_close == after_save),
            (true, false),
            "(Save sent it again, the close dropped it silently); errors were {errors:?}"
        );
    }
}
