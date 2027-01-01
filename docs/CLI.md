# Command line for scripts and AI agents

`basecraft-cli` drives BaseCraft without a GUI. Every command prints **JSON**,
so tools and AI agents can read the results directly. Nothing is written to disk unless
you pass `-o <out.fmp12>` or `--in-place`; without them, writes are dry runs.
(`new-file` and `recover` always write the file they are named for, `check` its log.)
`--in-place` writes the file it opened as FileMaker does: only the pages that
changed, in place (a `.basecraft-journal` file stands next to it during the
write, so that a crash is undone at the next opening). `--whole-file` writes it as a whole new file
instead. A file left open by a crash is checked when opened (lines appended to
`Recuperer.log` next to it) and refused when the check finds damage: use
`recover`. The app saves in place too; `in_place_saves=false` in its settings
file (`%APPDATA%\BaseCraft\preferences.txt`, `~/.config/basecraft/preferences.txt`)
makes it write whole files.

```sh
basecraft-cli info    Contacts.fmp12                       # tables, fields, relationships, layouts, value lists
basecraft-cli records Contacts.fmp12 Contacts --find "First Name=ad" --sort "Last Name:desc" --limit 20
basecraft-cli eval    Contacts.fmp12 'Upper ( ${Last Name} )' --table Contacts --record 2
basecraft-cli new     Contacts.fmp12 Contacts "First Name=Ada" "Last Name=Lovelace" -o out.fmp12
basecraft-cli set     Contacts.fmp12 Contacts 2 "Company=Navy" --in-place
basecraft-cli delete  Contacts.fmp12 Contacts 2 --in-place
basecraft-cli scripts Contacts.fmp12                       # scripts and their steps
basecraft-cli run-script Contacts.fmp12 "Sort by Name" --layout "Contact List" [--param P] [--answer 2] [-o out.fmp12]
basecraft-cli save-copy Contacts.fmp12 -o Copy.fmp12 [--kind copy|compacted|clone|self-contained]
basecraft-cli save-xml Contacts.fmp12 -o Contacts.xml       # Save a Copy as XML (structure)
basecraft-cli check Contacts.fmp12            # consistency check, appends Recuperer.log
basecraft-cli recover Contacts.fmp12 [-o out.fmp12] [--mode rebuild|logical|asis] [--no-schema] [--no-structure] [--no-indexes] [--indexes-later] [--keep-cache]
```

* `records` uses FileMaker's find syntax (`=`, `==`, `*`, `<`, `>`, ranges `a...b`,
  `--omit` requests) and FileMaker's sort.
* `new` applies auto-enter options (serials, UUIDs, timestamps). `new` and `set` report
  validation failures in `validation_errors`.
* In `eval`, field names that contain spaces go between `${…}`.
* **Session mode** keeps a file open and reads one JSON command per line on stdin, replying
  with one JSON line each:

```sh
basecraft-cli session Contacts.fmp12
{"cmd":"records","args":["Contacts","--find","Company=Navy"]}
{"cmd":"set","args":["Contacts","1","Company=Army"]}
{"cmd":"save","args":["-o","out.fmp12"]}
{"cmd":"quit"}
```

Files written by the CLI open in FileMaker Pro 26.

## Manage Database: new files, tables, fields, relationships and value lists

```sh
basecraft-cli new-file   Shop.fmp12 --table Customers               # a new, empty database; refused if the file exists
basecraft-cli schema add-table   Shop.fmp12 Orders --in-place         # table + occurrence + layout
basecraft-cli schema add-field   Shop.fmp12 Orders Id --type number --serial 1 --unique --in-place
basecraft-cli schema add-field   Shop.fmp12 Orders Amount --type number --range 0:10000 --in-place
basecraft-cli schema add-field   Shop.fmp12 Orders Label --calc '"#" & Id & " " & Amount' --in-place
basecraft-cli schema add-field   Shop.fmp12 Orders Total --summary total:Amount --in-place
basecraft-cli schema set-options Shop.fmp12 Orders Amount --not-empty --index all --in-place
basecraft-cli schema rename      Shop.fmp12 field Orders Amount Price --in-place
basecraft-cli schema rename      Shop.fmp12 table Orders Sales --in-place
basecraft-cli schema delete      Shop.fmp12 field Sales Label --in-place
basecraft-cli schema delete      Shop.fmp12 table Sales --in-place   # its occurrences stay; --with-occurrences deletes them too
```

```sh
# Customers (Id, Name, Limit) and Orders (CustomerId, Amount, Date):
basecraft-cli schema add-occurrence   Shop.fmp12 Orders "Big orders" --in-place      # another occurrence of Orders
basecraft-cli schema add-relationship Shop.fmp12 Customers Orders "Id = CustomerId" \
    --create-right --delete-right --sort-right Date:desc --in-place
basecraft-cli schema add-relationship Shop.fmp12 Customers "Big orders" "Id = CustomerId" "Limit < Amount" --in-place
basecraft-cli schema set-relationship Shop.fmp12 Customers Orders --no-delete-right --in-place
basecraft-cli schema add-field        Shop.fmp12 Orders CustomerName --lookup Customers::Name --if-no-match value:? --in-place
basecraft-cli schema add-valuelist    Shop.fmp12 Sizes S M L --in-place
basecraft-cli schema add-valuelist    Shop.fmp12 Customers --from-field Customers::Id --second Customers::Name --second-only --in-place
basecraft-cli schema add-field        Shop.fmp12 Orders Size --in-list Sizes --max-chars 1 --message "S, M or L" --in-place
basecraft-cli schema rename           Shop.fmp12 occurrence "Big orders" Large --in-place
basecraft-cli schema delete           Shop.fmp12 relationship Customers Large --in-place   # also: occurrence, valuelist
```

* Field options: `--type text|number|date|time|timestamp|container`, `--comment`;
  `--calc FORMULA` (`--unstored`) or `--summary total|average|count|minimum|maximum|stdev|fraction|list:Field`;
  auto-enter `--serial NEXT`, `--stamp creation-date|creation-time|creation-timestamp|creation-name|creation-account`
  (or `modification-…`), `--auto-calc FORMULA` (`--replace`, `--always-evaluate`), `--constant VALUE`,
  `--prohibit-modification`; validation `--not-empty`, `--unique`, `--existing`, `--range LOW:HIGH`,
  `--validate FORMULA`, `--always-validate`, `--strict` (no override), `--in-list VALUELIST`,
  `--max-chars N`, `--message TEXT` (or `--message-calc FORMULA`); serial `--increment N`;
  lookups `--lookup Occurrence::Field` (`--lookup-from Occurrence`, `--if-no-match
  none|lower|higher|value:TEXT`, `--copy-empty`); summaries `--running`, `--restart-by Field`,
  `--weighted-by Field`, `--subtotal-by Field`; storage `--global`, `--repetitions N`,
  `--index none|minimal|all`, `--no-auto-index`. With `set-options`, `--name NEW` renames and
  `--no-<option>` turns an option off.
* Relationships join two table occurrences with one or more `Field op Field` arguments, the
  operator being `=`, `≠` (`!=`), `<`, `≤` (`<=`), `>`, `≥` (`>=`) or `×` (`x`). Options per
  side: `--create-left/right`, `--delete-left/right`, `--sort-left/right Field[:desc]`
  (repeated); `set-relationship` takes the same arguments (new predicates replace the old
  ones) and `--no-…`. As in FileMaker, two occurrences have at most one relationship and the
  graph has no cycles: relate a new occurrence instead.
* Value lists take custom values as arguments, or `--from-field Occurrence::Field` with
  `--second Occurrence::Field`, `--second-only`, `--sort-second`, `--related-from Occurrence`.
* Lookups copy when the match field changes (`set`, `new`, scripts) as in FileMaker, and
  deleting a record deletes the related records its relationships say to delete.
* Calculations use FileMaker's syntax (fields of other tables as `Occurrence::Field`) and are
  compiled the way FileMaker stores them, so FileMaker evaluates them.
* A new table gets a table occurrence and an empty layout of the same name. Deleting a table
  keeps its occurrences, which then have no table; `--with-occurrences` deletes them and
  their relationships too.

## Import, export and PDF

```sh
basecraft-cli export    Contacts.fmp12 Contacts -o out.csv --field "First Name" --field "Phone Numbers::Number" --sort "Last Name"
basecraft-cli import    Contacts.fmp12 Contacts people.xlsx --names --mode update --match Email --add-remaining -o out.fmp12
basecraft-cli print-pdf Contacts.fmp12 "Contact List" -o list.pdf --paper a4 --landscape --sort Initial
```

* `export` writes the found set (`--find`, `--omit`, `--sort`) as `csv`, `tab`, `mer`
  (Merge), `xml` (FMPXMLRESULT), `xlsx` or `json`, chosen by `--format` or the `-o`
  extension. Without `-o`, text formats are returned in `content`. `--field` picks
  fields (`Occurrence::Field` for related fields; default: every field). `--formatted`
  exports values in the file's display formats instead of as stored. As in FileMaker,
  returns inside fields become vertical tabs, and repetitions are joined with
  the group separator (ASCII 29). In `csv`, `tab` and `xlsx` each related record
  after the first adds a line; `mer` joins them with the group separator.
* `import` reads `csv`, `tab`, `mer` or `xlsx`. `--names` takes field names from the
  first row (columns map by name); `--map Field` (repeated) maps columns in order.
  `--mode add` (default), `update` (records of the found set whose `--match` fields
  equal the row's; `--add-remaining` adds the others) or `replace` (row *n* into
  record *n* of the found set). Auto-enter applies unless `--no-auto-enter`;
  validation failures are reported, and records failing a field that validates
  "always" are skipped. Like `new`, it writes only with `-o` or `--in-place`.
* `import … feed.xml --xsl transform.xsl` applies an XSL style sheet (a file or an
  `http(s)://` URL) to an XML source first; its result must be FMPXMLRESULT
  (another grammar, FMPDSORESULT included, is error 717; malformed XML 718).
* `import Contacts.fmp12 Contacts photos/` imports a folder (FileMaker's folder
  import): one record per picture, sorted by name, with the source fields
  `Image`, `Nom du fichier`, `Chemin d'accès au fichier`, `Miniature d'image`
  (`--map` in that order). `--reference` stores `image:/…` references instead of
  the pictures, `--subfolders` adds the subfolders' files, `--text-files` imports
  `.txt` files (`Texte`, name, path). `skipped_files` counts the files of the
  other kind.
* Without `--charset`, `import` finds a text file's character set (UTF-8, UTF-16, else
  Windows).
* `import Contacts.fmp12 Contacts --odbc-dsn Sales --odbc-user me --odbc-sql "SELECT …"`
  imports an ODBC query's rows (column names map by name). The password comes from
  `BASECRAFT_ODBC_PASSWORD`, else a prompt on a terminal; it is never a command-line
  argument (`--odbc-password` is refused). Windows builds have ODBC; on Linux and
  macOS build `basecraft-cli` with `--features odbc` (see [ODBC import](USING.md#odbc-import)).
* `print-pdf` lays the layout out as Preview mode does (header and footer on every
  page, body per record, sub-summaries for the sorted break fields, grand summaries,
  summary fields). It uses the file's page setup, or the usual paper of your region,
  with the layout's fixed margins, or on a Mac the file's, or 12 points. `--paper letter|a4`,
  `--landscape` and `--margin` override it.

## MCP server (Claude and other AI agents)

`basecraft-cli mcp [file.fmp12]` is a [Model Context Protocol](https://modelcontextprotocol.io)
server on stdio. It exposes these tools:

* `open_file`, `new_file`, `describe_database`;
* `find_records`, `evaluate`;
* `create_record`, `update_record`, `delete_record`;
* `create_table`, `create_field` (types, calculations, summaries, auto-enter, lookups, validation, storage);
* `create_occurrence`, `create_relationship`, `create_valuelist`;
* `list_scripts`, `run_script`;
* `export_records`, `import_records`, `print_pdf`;
* `save_file`;
* `remote_command` (a hosted file, see below).

Changes stay in memory until `save_file` is called. For `remote_command`, the environment
variable that holds the password must be named `BASECRAFT_FMS_…`.

Container files that a database keeps outside its own folder are read and written only in
the folders given with `--container-folder DIR` (repeatable, also for `mcp`).

In `run-script`, steps that need the application (Print, Save as PDF or Excel, Open URL,
Send Mail…) return error 3.

## Remote files (FileMaker Server, Data API)

BaseCraft can also work on a file hosted by FileMaker Server, through the
server's [Data API](https://help.claris.com/en/data-api-guide/). In the app,
**File › Open Remote…** asks for the host, the database, an account and its
password. Browse, Find, sort, List and Table views then work on the hosted
records, and committed changes go straight back to the server.
**File › Perform Script on Server…** runs the file's scripts there. Layout
mode, schema changes and Manage Security are not available for a hosted file,
because the Data API does not offer them.

From the command line, `--remote` takes the place of the file. The password
comes from an environment variable (`--password-env`) or from stdin
(`--password-stdin`), so it never appears on the command line:

```sh
read -rs FMS_PASSWORD && export FMS_PASSWORD          # typed, not echoed
R="--remote https://fms.example.com/Contacts --account api --password-env FMS_PASSWORD"
basecraft-cli info       $R                                          # layouts, fields, scripts
basecraft-cli records    $R "Contact List" --sort "Last Name:desc" --limit 20
basecraft-cli find       $R "Contact List" --find "City=Paris" --omit "Status=Closed"
basecraft-cli new        $R "Contact List" "First Name=Ada" "Last Name=Lovelace"
basecraft-cli set        $R "Contact List" 12 "Company=Navy" --mod-id 3   # refused if changed since
basecraft-cli delete     $R "Contact List" 12
basecraft-cli run-script $R "Send Reminders" --layout "Contact List" --param 7
```

* The account's privilege set needs the **fmrest** extended privilege
  ("Access via FileMaker Data API"). `basecraft-cli privileges set file.fmp12
  "Set" --extended fmrest --in-place` grants it before hosting.
* Certificates are checked. `--insecure` (or the app's checkbox) accepts a
  self-signed certificate, with a warning. Use it only for your own test
  servers.
* Records are addressed by layout, as in the Data API; `recordId` and `modId`
  come back with each record. FileMaker's error codes are kept (`212` wrong
  password, `9` no access, `306` record changed by someone else…).
* Not in the web version yet.

```sh
cargo install --path crates/cli                      # installs basecraft-cli
claude mcp add basecraft -- basecraft-cli mcp         # Claude Code
```

Claude Desktop (`claude_desktop_config.json`):

```json
{ "mcpServers": { "basecraft": { "command": "basecraft-cli", "args": ["mcp"] } } }
```
