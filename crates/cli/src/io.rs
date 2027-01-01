//! Export Records, Import Records and print to PDF (CLI `export`, `import`,
//! `print-pdf`; MCP `export_records`, `import_records`, `print_pdf`).

use engine::charset::Charset;
use engine::export::{Format, columns};
use engine::import::{Mapping, Mode, Options, import};
use serde_json::{Value as Json, json};

use crate::{Doc, Opts, Res, found_set, sorted_by};

/// Occurrence a table name refers to: the occurrence of that name, else
/// the first occurrence of the table.
fn occurrence(d: &Doc, name: &str, table: u32) -> Res<u32> {
    d.db.occurrences
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case(name) && o.base_table == table)
        .or_else(|| d.db.occurrences.iter().find(|o| o.base_table == table))
        .map(|o| o.id)
        .ok_or_else(|| format!("table {name:?} has no table occurrence"))
}

fn format_of(explicit: Option<&str>, path: Option<&str>) -> Res<Format> {
    match (explicit, path) {
        (Some(f), _) => Format::from_name(f).ok_or_else(|| format!("unknown format {f:?}")),
        (None, Some(p)) => Format::from_name(p).ok_or_else(|| {
            format!("cannot tell the format of {p:?}: add --format csv|tab|mer|xml|xlsx|json")
        }),
        (None, None) => Ok(Format::Csv),
    }
}

/// `--charset`, if given.
fn charset(o: &Opts) -> Res<Option<Charset>> {
    let named = |c: &str| {
        Charset::from_name(c).ok_or_else(|| {
            format!("unknown character set {c:?} (utf-8, utf-16, windows, mac, ascii)")
        })
    };
    o.charset.as_deref().map(named).transpose()
}

pub fn export(d: &Doc, table: &str, o: &Opts) -> Res<Json> {
    if !d.db.can_export() {
        return Err(format!(
            "{} (error {})",
            engine::DENIED_MESSAGE,
            engine::RECORD_DENIED
        ));
    }
    let t = d.table(table)?;
    let to = occurrence(d, table, t.id)?;
    let mut found = found_set(d, t, &o.query)?;
    found.truncate(o.query.limit.unwrap_or(usize::MAX));
    let format = format_of(o.format.as_deref(), o.out.as_deref())?;
    let cols = columns(&d.db, to, &o.fields)?;
    let file_name = std::path::Path::new(&d.path)
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    // The layout whose field formats --formatted applies (--layout, else
    // the table's first layout).
    let layout =
        d.db.layouts
            .iter()
            .filter(|l| (l.table_occurrence & 0xFFF) as u32 == to)
            .find(|l| {
                o.layout
                    .as_deref()
                    .is_none_or(|n| l.name.eq_ignore_ascii_case(n))
            })
            .map(|l| l.id);
    let opts = engine::export::Options {
        format,
        charset: charset(o)?.unwrap_or(Charset::Utf8),
        formatted: o.formatted,
        fields: o.fields.clone(),
        group_by: o.group_by.clone(),
        sort: sorted_by(d, t, &o.query)?,
    };
    let bytes = engine::export::export(&d.db, to, &found, layout, &file_name, &opts)?;
    let fields: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
    let summary =
        json!({ "exported": found.len(), "format": format!("{format:?}"), "fields": fields });
    match &o.out {
        Some(path) => {
            d.not_itself(path)?;
            write_out(path, &bytes)?;
            Ok(json!({ "path": path, "bytes": bytes.len(), "export": summary }))
        }
        None if matches!(format, Format::Xlsx | Format::Dbf | Format::Fmp12) => {
            Err(format!("{format:?} export needs -o <file>"))
        }
        None => Ok(json!({ "export": summary, "content": String::from_utf8_lossy(&bytes) })),
    }
}

/// Writes an output file: one already there stays whole when that fails.
fn write_out(path: &str, bytes: &[u8]) -> Res<()> {
    let p = std::path::Path::new(path);
    // `/dev/stdout` and the like cannot be replaced.
    let device = std::fs::metadata(p).is_ok_and(|m| !m.is_file());
    if device {
        std::fs::write(p, bytes)
    } else {
        fmstore::session::write_atomic(p, bytes)
    }
    .map_err(|e| format!("{path}: {e}"))
}

/// `--odbc-dsn`: the query's rows (column labels first); an error names
/// IO-05's code (802 the data source, 1408 the query).
fn odbc_rows(d: &Doc, dsn: &str, o: &Opts) -> Res<Vec<Vec<String>>> {
    if !engine::odbc::AVAILABLE {
        return Err(
            "ODBC import is not in this build (build basecraft-cli with --features odbc)".into(),
        );
    }
    let sql = o.odbc_sql.as_deref().ok_or("--odbc-dsn needs --odbc-sql")?;
    let user = o.odbc_user.as_deref().unwrap_or("");
    let password = odbc_password(dsn)?;
    engine::odbc::query(dsn, user, &password, sql, &d.db.locale)
        .map_err(|(code, m)| format!("{m} (error {code})"))
}

/// `BASECRAFT_ODBC_PASSWORD`, else a line typed at a prompt (only on a
/// terminal: a `session` reads its commands from stdin), else none.
/// Never printed.
fn odbc_password(dsn: &str) -> Res<String> {
    use std::io::IsTerminal;
    if let Ok(pw) = std::env::var("BASECRAFT_ODBC_PASSWORD") {
        return Ok(pw);
    }
    if !std::io::stdin().is_terminal() {
        return Ok(String::new());
    }
    eprint!("ODBC password for {dsn}: ");
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

/// `import`: a file, a folder, or (`source` `None`) an ODBC query.
pub fn import_file(d: &mut Doc, table: &str, source: Option<&str>, o: &Opts) -> Res<Json> {
    let tid = d.table(table)?.id;
    let cs = charset(o)?;
    let (source, rows) = match (source, o.odbc_dsn.as_deref()) {
        (None, Some(dsn)) => (dsn, Some(odbc_rows(d, dsn, o)?)),
        (Some(s), None) => (s, None),
        (None, None) => return Err("import: missing source file (or --odbc-dsn)".into()),
        _ => return Err("import: give a source file or --odbc-dsn, not both".into()),
    };
    let odbc = rows.is_some();
    let folder = !odbc && std::path::Path::new(source).is_dir();
    let format = if folder || odbc {
        Format::Tab
    } else {
        format_of(o.format.as_deref(), Some(source))?
    };
    // The style sheet's text (a file or an HTTP URL).
    let xsl = match &o.xsl {
        Some(_) if format != Format::Xml => return Err("--xsl needs an XML source".into()),
        Some(x) => Some(engine::charset::decode(
            &remote::http::read(x)?,
            Charset::Utf8,
        )),
        None => None,
    };
    // A folder (IO-06): its pictures and the files of the other kind.
    let mut pictures = Default::default();
    let mut skipped_files = 0;
    let (mut containers, mut unread) = Default::default();
    let mut text_cells = Default::default();
    let rows = if let Some(rows) = rows {
        rows
    } else if folder {
        let f = fmstore::textio::FolderOptions {
            subfolders: o.subfolders,
            pictures: !o.text_files,
            by_reference: o.reference,
        };
        let mut src =
            engine::import::read_folder(&fmstore::runtime::RealFs, std::path::Path::new(source), f)
                .map_err(|code| match code {
                    fmstore::folderimport::NONE_FOUND => {
                        format!(
                            "{} (error {code})",
                            fmstore::english::english(fmstore::folderimport::NONE_FOUND_ALERT)
                        )
                    }
                    _ => format!("{source}: folder not found (error {code})"),
                })?;
        if let Some(cs) = cs {
            src.read_as(cs);
        }
        pictures = src.pictures;
        skipped_files = src.skipped;
        src.rows
    } else {
        let bytes = fmstore::session::read_path(source).map_err(|e| format!("{source}: {e}"))?;
        if format == Format::Fmp12 {
            // One table of another FileMaker file (--source-table, else the first).
            let tables = engine::import::fmp12_source(&bytes, &d.db.locale)?;
            let pick = tables.into_iter().find(|t| {
                o.source_table
                    .as_deref()
                    .is_none_or(|n| t.name.eq_ignore_ascii_case(n))
            });
            let t = pick.ok_or_else(|| format!("{source}: no such source table"))?;
            (containers, unread) = (t.containers, t.unread);
            t.rows
        } else if format == Format::Xlsx {
            let (rows, texts) = engine::import::xlsx_cells(&bytes, None)?;
            text_cells = texts;
            rows
        } else {
            let read = Options {
                format,
                // As the import dialog reads it.
                charset: cs.unwrap_or_else(|| engine::charset::detect(&bytes)),
                delimiter: o.delimiter,
                stylesheet: xsl,
                ..Default::default()
            };
            engine::import::read_source(&read, &bytes)?
        }
    };
    // FileMaker files, XML, DBF, folders and ODBC name their fields in the first row.
    let names =
        o.names || folder || odbc || matches!(format, Format::Fmp12 | Format::Xml | Format::Dbf);
    let mapping = if o.by_name || (names && o.map.is_empty()) {
        Mapping::ByName
    } else {
        Mapping::ByOrder(o.map.clone())
    };
    let mode = match o.mode.as_deref().unwrap_or("add") {
        "add" => Mode::Add,
        "update" => Mode::Update {
            match_fields: o.matches.clone(),
            add_remaining: o.add_remaining,
        },
        "replace" => Mode::Replace {
            add_remaining: o.add_remaining,
        },
        m => return Err(format!("unknown import mode {m:?} (add, update, replace)")),
    };
    let found = found_set(d, d.table(table)?, &o.query)?;
    let opts = Options {
        format,
        first_row_names: names,
        mapping,
        mode,
        auto_enter: !o.no_auto_enter,
        auto_off: Default::default(),
        charset: cs.unwrap_or(Charset::Utf8),
        delimiter: o.delimiter,
        split_repetitions: o.split_repetitions,
        pictures,
        containers,
        text_cells,
        sheet: None,
        stylesheet: None,
        odbc,
    };
    let r = import(&mut d.db, tid, &found, rows, &opts);
    // Records the account may not change are counted as skipped.
    let code = d.db.last_denied();
    let r = r.map_err(|e| match code {
        Some(c) => format!("{e} (error {c})"),
        None => e,
    })?;
    let t = d.db.table(tid).ok_or("no table")?;
    Ok(json!({
        "table": t.name,
        "added": r.added.len(),
        "updated": r.updated.len(),
        "skipped": r.skipped,
        "skipped_files": skipped_files,
        // Container fields whose files the source keeps outside.
        "container_files_not_read": unread,
        "added_ids": r.added,
        "updated_ids": r.updated,
        "validation_errors": r.errors.iter().map(|e| json!({
            "row": e.row,
            "field": t.field(e.field).map(|f| f.name.clone()),
            "rule": format!("{:?}", e.rule),
            "record_skipped": e.skipped,
        })).collect::<Vec<_>>(),
    }))
}

pub fn print_pdf(d: &Doc, layout: &str, o: &Opts) -> Res<Json> {
    if !d.db.can_print() {
        return Err(format!(
            "{} (error {})",
            engine::DENIED_MESSAGE,
            engine::RECORD_DENIED
        ));
    }
    let l =
        d.db.layouts
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(layout) && l.table_occurrence != 0)
            .filter(|l| d.db.layout_access(l.id) != fmp12::security::NO_ACCESS)
            .ok_or_else(|| format!("no layout named {layout:?}"))?;
    let t =
        d.db.table_of((l.table_occurrence & 0xFFF) as u32)
            .ok_or("layout has no table")?;
    let mut found = found_set(d, t, &o.query)?;
    found.truncate(o.query.limit.unwrap_or(usize::MAX));
    // The layout's own fields: not a related break field's number.
    let to = (l.table_occurrence & 0xFFF) as u32;
    let mut sort = sorted_by(d, t, &o.query)?;
    for k in &mut sort {
        (k.from, k.key.to) = (to, to);
    }
    // PRN-01 §2.8.1: the page setup is the file's, its margins too on a
    // Mac; 12 points elsewhere (§2.3–2.4), or the layout's fixed ones.
    let of_mac = fmstore::file_options::has_mac_page_setup(d.file.bytes());
    let mut setup = fmstore::file_options::read_page_setup(d.file.bytes())
        .map_or_else(print::PageSetup::usual, |c| {
            print::PageSetup::stored(&c, of_mac)
        });
    if let Some(p) = o.paper.as_deref() {
        // Their places in `print::PAPER_SIZES`.
        setup = match p {
            "letter" => setup.on(1),
            "a4" => setup.on(0),
            p => return Err(format!("unknown paper {p:?} (letter, a4)")),
        };
        setup.landscape = false;
    }
    setup.landscape |= o.landscape;
    let paper = setup.paper(match o.margin {
        Some(m) => [m; 4],
        None if l.options & fmstore::labels::F1_FIXED_MARGINS != 0 => {
            // Stored as top, left, bottom, right.
            let [t, l, b, r] = l.margins;
            [t, r, b, l]
        }
        None => setup.page_margins().unwrap_or([12.0; 4]),
    });
    let out = o.out.as_deref().ok_or("print-pdf needs -o <file.pdf>")?;
    // The layouts carry their charts (`fmstore::charts`).
    let charts = print::Charts::new();
    let folder = std::path::Path::new(&d.path).parent();
    let folder = folder.map(std::path::Path::to_path_buf);
    let references = move |paths: &str| {
        let (p, _) = script::files::reference_picture(paths, folder.as_deref())?;
        std::fs::read(p).ok()
    };
    let print = print::PrintOptions {
        references: Some(&references),
        ..Default::default()
    };
    let (bytes, pages) =
        print::pdf_from(&d.db, &charts, l.id, &found, &sort, &paper, None, &print)?;
    d.not_itself(out)?;
    write_out(out, &bytes)?;
    Ok(json!({ "path": out, "pages": pages, "records": found.len(), "layout": l.name }))
}

#[cfg(test)]
mod tests {
    use crate::{Doc, opts, run};

    fn args(v: &[&str]) -> crate::Opts {
        opts(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    /// PRN-02 §2.8.2: a picture kept beside the file prints; that file gone,
    /// or on another computer, the page prints all the same.
    #[test]
    fn prints_the_picture_of_a_reference() {
        let dir = std::env::temp_dir().join(format!("basecraft-refpdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |n: &str| dir.join(n).to_str().unwrap().to_string();
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("Docs").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let spec = fmp12::schema_edit::FieldSpec::new("Pic", fmp12::schema::DataType::Container);
        let pic = db.add_field(&mut file, t, &spec).unwrap();
        let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
        let mut layouts = fmp12::layouts::layouts(&file).unwrap();
        let l = &mut layouts[0];
        let top = l.parts.iter().find(|p| p.kind == 4).unwrap().top;
        l.objects.push(fmp12::layouts::LayoutObject {
            id: 100,
            kind: 1,
            bounds: fmp12::layouts::Bounds {
                top,
                left: 10.0,
                bottom: top + 100.0,
                right: 130.0,
            },
            field: Some((l.table_occurrence, u64::from(pic), 1)),
            ..Default::default()
        });
        let bytes = fmp12::save::save_layouts(&file, &layouts).unwrap();
        std::fs::write(p("db.fmp12"), bytes).unwrap();
        let mut d = Doc::open(&p("db.fmp12"), None).unwrap();
        // A 1 × 1 BMP.
        let mut bmp = b"BM".to_vec();
        for v in [58u32, 0, 54, 40, 1, 1, 24 << 16 | 1] {
            bmp.extend(v.to_le_bytes());
        }
        bmp.resize(58, 0);
        std::fs::write(p("p.bmp"), bmp).unwrap();
        let mut pictures = |reference: &str| {
            let new = run(&mut d, "new", &args(&["Docs", reference])).unwrap();
            let id = new["record"]["id"].to_string();
            let layout = d.db.layouts[0].name.clone();
            let out = p("out.pdf");
            let r = run(&mut d, "print-pdf", &args(&[&layout, "-o", &out])).unwrap();
            assert!(r["pages"].as_u64() > Some(0), "{r}");
            run(&mut d, "delete", &args(&["Docs", &id])).unwrap();
            let bytes = std::fs::read(&out).unwrap();
            let image = b"/Subtype /Image";
            bytes.windows(image.len()).filter(|w| w == image).count()
        };
        assert_eq!(pictures("Pic=image:p.bmp"), 1);
        assert_eq!(pictures("Pic=image:gone.bmp"), 0);
        assert_eq!(pictures("Pic=image://host/share/p.bmp"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `import` finds a text file's character set as the import dialog
    /// does; `--charset` is for a folder's files too. `print-pdf` prints on
    /// the file's own paper.
    #[test]
    fn character_sets_and_paper() {
        let dir = std::env::temp_dir().join(format!("basecraft-ansi-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("imp")).unwrap();
        let p = |n: &str| dir.join(n).to_str().unwrap().to_string();
        crate::schema::new_file(&p("db.fmp12"), "People").unwrap();
        // 1000 × 500 points, landscape: 500 × 1000 upright.
        let mut bytes = std::fs::read(p("db.fmp12")).unwrap();
        let layout = fmstore::update::Layout::default();
        fmstore::file_options::write_page_setup(&mut bytes, (500.0, 1000.0), true, layout).unwrap();
        fmstore::file_options::set_data_entry_choice(
            &mut bytes,
            fmstore::file_options::TextEntry::File,
            fmstore::update::Layout::default(),
        )
        .unwrap();
        std::fs::write(p("db.fmp12"), bytes).unwrap();
        let mut d = Doc::open(&p("db.fmp12"), None).unwrap();
        // LOC-01 §3.3: the file asks for its saved settings.
        let state = run(&mut d, "eval", &args(&["Get ( UseSystemFormatsState )"])).unwrap();
        assert_eq!(state["result"], 0, "{state}");
        run(&mut d, "schema", &args(&["add-field", "People", "Name"])).unwrap();
        std::fs::write(p("in.csv"), b"Zo\xEB\r\n").unwrap();
        std::fs::write(p("imp/a.txt"), b"Zo\x91").unwrap();
        let import = ["People", &p("in.csv"), "--map", "Name"].map(String::from);
        run(&mut d, "import", &opts(&import).unwrap()).unwrap();
        let folder = ["People", &p("imp"), "--text-files", "--charset", "mac"];
        let folder = [&folder[..], &["--map", "Name"]].concat();
        run(&mut d, "import", &args(&folder)).unwrap();
        let t = d.db.tables.iter().find(|t| t.name == "People").unwrap();
        let f = t.field_by_name("Name").unwrap().id;
        let names: Vec<_> = t.records.iter().map(|r| r.values[&f].as_str()).collect();
        assert_eq!(names, ["Zoë", "Zoë"]);
        let layout = d.db.layouts[0].name.clone();
        let mut page = |more: &[&str]| {
            let out = p("out.pdf");
            let a = [&[layout.as_str(), "-o", &out], more].concat();
            run(&mut d, "print-pdf", &args(&a)).unwrap();
            let pdf = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
            let at = pdf.find("/MediaBox").unwrap();
            pdf[at..].split_inclusive(']').next().unwrap().to_string()
        };
        assert!(page(&[]).contains("1000 500"), "{}", page(&[]));
        // The file already there stays when the new one cannot be written.
        std::fs::create_dir(p("out.csv.basecraft-tmp")).unwrap();
        std::fs::write(p("out.csv"), "kept").unwrap();
        let e = ["People", "-o", &p("out.csv")].map(String::from);
        assert!(
            run(
                &mut Doc::open(&p("db.fmp12"), None).unwrap(),
                "export",
                &opts(&e).unwrap()
            )
            .is_err()
        );
        assert_eq!(std::fs::read(p("out.csv")).unwrap(), b"kept");
        assert!(page(&["--paper", "letter"]).contains("612 792"));
        assert!(page(&["--paper", "a4", "--landscape"]).contains("842 595"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `import --xsl`: an XML source of another grammar through a style
    /// sheet; `--xsl` without XML and a file with `--odbc-dsn` refused.
    #[test]
    fn import_xml_with_style_sheet() {
        let dir = std::env::temp_dir().join(format!("basecraft-xsl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |n: &str| dir.join(n).to_str().unwrap().to_string();
        crate::schema::new_file(&p("db.fmp12"), "People").unwrap();
        let mut d = Doc::open(&p("db.fmp12"), None).unwrap();
        run(&mut d, "schema", &args(&["add-field", "People", "Name"])).unwrap();
        run(&mut d, "schema", &args(&["add-field", "People", "City"])).unwrap();
        std::fs::write(
            p("in.xml"),
            r#"<people><person city="Paris"><name>Ann</name></person><person city="Lyon"><name>Bob</name></person></people>"#,
        )
        .unwrap();
        std::fs::write(
            p("in.xsl"),
            r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <FMPXMLRESULT xmlns="http://www.filemaker.com/fmpxmlresult">
      <METADATA><FIELD NAME="Name"/><FIELD NAME="City"/></METADATA>
      <RESULTSET>
        <xsl:for-each select="people/person">
          <ROW><COL><DATA><xsl:value-of select="name"/></DATA></COL><COL><DATA><xsl:value-of select="@city"/></DATA></COL></ROW>
        </xsl:for-each>
      </RESULTSET>
    </FMPXMLRESULT>
  </xsl:template>
</xsl:stylesheet>"#,
        )
        .unwrap();
        let r = run(
            &mut d,
            "import",
            &args(&["People", &p("in.xml"), "--xsl", &p("in.xsl")]),
        )
        .unwrap();
        assert_eq!(r["added"], 2, "{r}");
        let r = run(&mut d, "records", &args(&["People", "--find", "City=Lyon"])).unwrap();
        assert!(r.to_string().contains("Bob"), "{r}");
        std::fs::write(p("in.csv"), "a,b\r\n").unwrap();
        let bad = |a: &[&str]| {
            run(
                &mut Doc::open(&p("db.fmp12"), None).unwrap(),
                "import",
                &args(a),
            )
        };
        assert!(bad(&["People", &p("in.csv"), "--xsl", &p("in.xsl")]).is_err());
        assert!(bad(&["People", &p("in.csv"), "--odbc-dsn", "Invented"]).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// SEC-02: a read-only account changes no schema, gets no XML copy and
    /// imports nothing, through any command; the schema of a file opened
    /// with full access changes.
    #[test]
    fn commands_keep_to_the_privileges() {
        use fmp12::security::{Account, Security, save};
        let dir = std::env::temp_dir().join(format!("basecraft-priv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |n: &str| dir.join(n).to_str().unwrap().to_string();
        let blank = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
        let f = fmp12::File::from_bytes(blank).unwrap();
        let s = Security::load(&f).unwrap();
        let mut new = s.clone();
        new.add_account(Account::new("ro", "test123", 3));
        std::fs::write(
            p("db.fmp12"),
            save(&f, &s.login("Admin", "").unwrap(), &new).unwrap(),
        )
        .unwrap();
        std::fs::write(p("in.csv"), "x\r\n").unwrap();
        let mut admin = Doc::open(&p("db.fmp12"), None).unwrap();
        let table = admin.db.tables[0].name.clone();
        run(&mut admin, "schema", &args(&["add-field", &table, "Extra"])).unwrap();
        let login = crate::Login {
            account: "ro".into(),
            password: "test123".into(),
        };
        let mut d = Doc::open(&p("db.fmp12"), Some(&login)).unwrap();
        let before = d.file.bytes().to_vec();
        for (cmd, a) in [
            ("schema", vec!["add-field", &*table, "Extra"]),
            ("schema", vec!["add-table", "Extra"]),
            ("import", vec![&*table, &p("in.csv")]),
        ] {
            let e = run(&mut d, cmd, &args(&a)).unwrap_err();
            assert!(e.contains(engine::DENIED_MESSAGE), "{cmd}: {e}");
        }
        assert!(d.save_xml(&p("out.xml")).is_err());
        assert!(!dir.join("out.xml").exists());
        assert_eq!(*d.file.bytes(), before[..]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Script steps' account changes stay through `accounts`, `privileges`
    /// and `schema`; an account without design rights is told no formula,
    /// relationship, value list definition or script step.
    #[test]
    fn accounts_of_scripts_and_the_design() {
        use serde_json::{Value as Json, json};
        let dir = std::env::temp_dir().join(format!("basecraft-design-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("db.fmp12").to_str().unwrap().to_string();
        let mut f =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
        let mut db = engine::Database::load(&f).unwrap();
        let table = db.tables[0].id;
        let secret = fmp12::schema_edit::FieldSpec::calculated(
            "Rate",
            fmp12::schema::DataType::Number,
            "7 * 191",
        );
        db.add_field(&mut f, table, &secret).unwrap();
        for (name, only) in [("Shown", false), ("Hidden", true)] {
            let spec = fmp12::schema_edit::CustomFunctionSpec {
                name: name.into(),
                params: Vec::new(),
                formula: "191 + 1".into(),
                full_access_only: only,
            };
            db.add_custom_function(&mut f, &spec).unwrap();
        }
        let source = fmp12::valuelists::Source::Custom("a\nb".into());
        db.add_value_list(&mut f, "Sizes", &source).unwrap();
        let script = fmp12::scripts::Script {
            id: 1,
            name: "Go".into(),
            options: 8,
            steps: vec![fmp12::scripts::Step::new(75)],
        };
        std::fs::write(
            &p,
            fmp12::scripts_save::save_scripts(&f, &[script]).unwrap(),
        )
        .unwrap();

        let mut d = Doc::open(&p, None).unwrap();
        let ro = d.db.privilege_sets.iter().find(|s| s.id == 3);
        let ro = ro.unwrap().name.clone();
        // As a script's Add Account leaves it.
        let tools: [(&str, &[&str]); 4] = [
            ("accounts", &["add", "tool", "--new-password", "test123"]),
            ("privileges", &["add", "Mine", "--records", "all"]),
            ("schema", &["add-table", "Extra"]),
            ("functions", &["add", "Late", "--calc", "1"]),
        ];
        for (i, (cmd, a)) in tools.iter().enumerate() {
            let name = format!("script{i}");
            d.db.add_account(&name, "test123", &ro, false).unwrap();
            run(&mut d, cmd, &args(a)).unwrap();
        }
        let all = crate::info(&d).to_string();
        assert!(all.contains("191") && all.contains("custom"), "{all}");
        assert!(crate::functions::list(&d).to_string().contains("Hidden"));
        d.save(&p, true).unwrap();
        d.db.add_account("last", "test123", &ro, false).unwrap();
        d.save(&p, true).unwrap();
        drop(d);
        for who in ["script0", "script1", "script2", "script3", "tool", "last"] {
            let login = crate::Login {
                account: who.into(),
                password: "test123".into(),
            };
            let d = Doc::open(&p, Some(&login)).unwrap_or_else(|e| panic!("{who}: {e}"));
            let mut info = crate::info(&d);
            // Its folder is named after the process, which can hold 191 too.
            info["file"] = Json::Null;
            let text = info.to_string();
            assert!(!text.contains("191"), "{text}");
            assert_eq!(info["relationships"], json!([]));
            let list = &info["value_lists"][0];
            assert_eq!(
                (&list["name"], &list["source"]),
                (&json!("Sizes"), &Json::Null)
            );
            let f = crate::functions::list(&d).to_string();
            assert!(
                f.contains("Shown") && !f.contains("Hidden") && !f.contains("191"),
                "{f}"
            );
            let s = crate::scripting::list(&d).unwrap();
            assert_eq!(
                (&s["scripts"][0]["name"], &s["scripts"][0]["steps"]),
                (&json!("Go"), &json!([]))
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn odbc_options() {
        let o = args(&[
            "People",
            "--odbc-dsn",
            "Invented DSN",
            "--odbc-user",
            "someone",
            "--odbc-sql",
            "SELECT 1",
        ]);
        assert_eq!(o.rest, ["People"]);
        assert_eq!(o.odbc_dsn.as_deref(), Some("Invented DSN"));
        assert_eq!(o.odbc_user.as_deref(), Some("someone"));
        assert_eq!(o.odbc_sql.as_deref(), Some("SELECT 1"));
        let pw = ["People", "--odbc-password", "invented"].map(String::from);
        assert!(opts(&pw).is_err());
        // No --odbc-sql: refused before any driver is asked.
        let mut d = {
            let dir = std::env::temp_dir().join(format!("basecraft-odbc-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join("db.fmp12").to_str().unwrap().to_string();
            crate::schema::new_file(&f, "People").unwrap();
            Doc::open(&f, None).unwrap()
        };
        let e = run(
            &mut d,
            "import",
            &args(&["People", "--odbc-dsn", "Invented"]),
        );
        assert!(e.is_err());
    }

    /// Import, export and print through the command dispatcher (skipped
    /// without the FileMaker templates).
    #[test]
    fn import_export_print_on_template() {
        let path = r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates\Contacts\en.fmp12";
        if !std::path::Path::new(path).exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("basecraft-io-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("in.csv");
        std::fs::write(
            &csv,
            "First Name,Last Name\r\nAda,Lovelace\r\nAlan,Turing\r\n",
        )
        .unwrap();
        let mut d = Doc::open(path, None).unwrap();
        let args = |v: &[&str]| opts(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        let r = run(
            &mut d,
            "import",
            &args(&["Contacts", csv.to_str().unwrap(), "--names"]),
        )
        .unwrap();
        assert_eq!(r["added"], 2);
        // Custom delimiter and Mac Roman; a DBF export read back.
        let semi = dir.join("in.txt");
        std::fs::write(&semi, b"First Name;Last Name\r\nZo\x91;Curie\r\n").unwrap();
        let src = semi.to_str().unwrap();
        let flags = ["--names", "--delimiter", ";", "--charset", "mac"];
        let r = run(
            &mut d,
            "import",
            &args(&[&["Contacts", src][..], &flags].concat()),
        )
        .unwrap();
        assert_eq!(r["added"], 1);
        let dbf = dir.join("out.dbf");
        let out = dbf.to_str().unwrap();
        let find = ["--find", "Last Name=Curie", "--field", "First Name"];
        run(
            &mut d,
            "export",
            &args(&[&["Contacts", "-o", out][..], &find].concat()),
        )
        .unwrap();
        let rows =
            engine::import::read_rows(engine::export::Format::Dbf, &std::fs::read(&dbf).unwrap());
        assert_eq!(rows.unwrap()[1], ["Zoë"]);
        let r = run(
            &mut d,
            "export",
            &args(&[
                "Contacts",
                "--field",
                "Last Name",
                "--sort",
                "Last Name:desc",
                "--format",
                "tab",
            ]),
        )
        .unwrap();
        assert_eq!(r["content"], "Turing\r\nLovelace\r\nCurie\r\n");
        // eval runs in the found set of --find/--sort (Get flags answered).
        let r = run(
            &mut d,
            "eval",
            &args(&[
                "Get ( RecordNumber ) & \"/\" & Get ( FoundCount ) & \" \" & GetNthRecord ( ${Last Name} ; 2 )",
                "--table",
                "Contacts",
                "--sort",
                "Last Name:desc",
            ]),
        )
        .unwrap();
        assert_eq!(r["result"], "1/3 Lovelace");
        let pdf = dir.join("out.pdf");
        let r = run(
            &mut d,
            "print-pdf",
            &args(&["Contact List", "-o", pdf.to_str().unwrap(), "--paper", "a4"]),
        )
        .unwrap();
        assert_eq!(r["pages"], 1);
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `new-file` and `print-pdf` never take the place of a database.
    #[test]
    fn a_database_is_never_replaced_by_an_output() {
        let dir = std::env::temp_dir().join(format!("basecraft-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("db.fmp12").to_str().unwrap().to_string();
        crate::schema::new_file(&p, "People").unwrap();
        let was = std::fs::read(&p).unwrap();
        assert!(crate::schema::new_file(&p, "Other").is_err());
        let mut d = Doc::open(&p, None).unwrap();
        let layout = d.db.layouts[0].name.clone();
        assert!(run(&mut d, "print-pdf", &args(&[&layout, "-o", &p])).is_err());
        assert!(std::fs::read(&p).unwrap() == was);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
