# Usability: what a user can do today

**Usable: 52 of 79 capabilities** (✅ only; 14 🟡 partial and 13 ❌ missing count as not usable) · audited 2026-12-02

Progress was tracked per specification, and no test walked a user's path: a user once
could not create fields because the Manage Database dialog did not exist, and nothing
caught it. This page counts what a user can do **through the UI**, not what the engine
can do. It is checked two ways:

* **The journey** (`crates/app/src/journey_tests.rs`, `cargo test -p basecraft journey`):
  one kittest that builds a file from nothing with menus, dialogs, clicks and typing
  only, then saves, closes and reopens it. A step the UI cannot do is a `missing("…")`
  that fails the test with the capability's name. Today it passes with no gap.
* **The menus**: `crates/app/tests/app01/known.tsv` (every difference from FileMaker's
  menu bars, with its reason) and `crates/app/tests/app01/greyed_with_selection.tsv`
  (every item still greyed in Layout mode with a field, a portal or a button selected).
  Both are tests: an item greyed anew fails until it is listed with a reason.

✅ works from the UI · 🟡 works with a real limit (named in Gap) · ❌ missing

## The journey, step by step

| # | Step | Result |
|---|------|--------|
| 1 | Launch Center › Create › Blank | ✅ (the file is “Untitled” until the first Save names it) |
| 2 | File › Manage › Database…: tables Clients and Factures; Nom (text), Id (number, serial); ClientId, Montant, Total (summary, total of Montant); NomMaj = Upper ( Nom ); Clients::Id = Factures::ClientId with creation on the Factures side; OK | ✅ |
| 3 | File › Manage › Value Lists…: a custom list | ✅ |
| 5 | Script Workspace: Set Error Capture [On], Set Variable $$p = Get ( ScriptParameter ), Go to Record [Next], Show Custom Dialog; a folder, the script moved into it; Save | ✅ (done before step 4, so the button can name the script) |
| 4 | Layout mode on Clients: Nom, Id, NomMaj placed; a portal onto Factures with Montant; a field as a pop-up menu on the value list; a button running the script with a parameter; a tab control with two tabs; Layouts › Save Layout | ✅ |
| 6 | Browse: two clients typed; two invoices through the portal's creation row; a value picked from the pop-up | ✅ |
| 7 | Find mode: a client by name; Show All; Sort Records (descending) | ✅ |
| 8 | Click the button: `$$p` is set (the custom dialog's OK clicked) | ✅ |
| 9 | File › Manage › Layouts…: duplicate the layout, delete the copy | ✅ |
| 10 | File › Save, File › Close, reopen from Launch Center › Recent: schema, records, related records, value list, layout objects, script and folder are all there | ✅ |

One boundary: the OS file dialog of a first Save is a native window a kittest cannot
drive; the test gives Save the path a user would type there.

Bugs the journey found, fixed with it:

* Edit Relationship, Sort Records and Portal Setup showed only the first three fields of
  their lists (a scroll area in a row one line tall): Id, Nom and Montant could not be
  seen without scrolling a three-line box.
* Sort Records: Descending after Move did nothing (the moved field was not selected).
* Buttons in Browse mode had no accessible name (screen readers, UI tests).
* File › Save did not add the file to Recent, so a new file could not be reopened from
  the Launch Center.

## Capabilities

### File and schema

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Create a blank file | 🟡 | Launch Center › Create › Blank | FileMaker asks for the name first; BaseCraft names the file at the first Save |
| Create a file from CSV, tab text or Excel | ✅ | Launch Center › Create › Convert | |
| Open a file | ✅ | File › Open…, Open Recent, Launch Center › Recent / Favorites | |
| Save the file | ✅ | File › Save (Ctrl+S) | FileMaker saves by itself; BaseCraft writes when asked |
| Close a file with unsaved changes | ❌ | File › Close | no “save changes?” question: unsaved changes are lost |
| Save a copy (copy, compacted, clone, self-contained, encrypted) | ✅ | File › Save a Copy As… | |
| Tables: create, rename, delete | ✅ | File › Manage › Database… › Tables | |
| Fields: create, change, duplicate, delete, every type | ✅ | Manage Database › Fields | |
| Field options: auto-enter, validation, storage | ✅ | Manage Database › Fields › Options… | |
| Calculation fields | ✅ | Manage Database › Fields (Calculation) › Specify Calculation | |
| Summary fields | ✅ | Manage Database › Fields (Summary) | |
| Relationships: pairs, create / delete / sort options | ✅ | Manage Database › Relationships › Add Relationship / Edit Relationship… | |
| Relationships graph | 🟡 | Manage Database › Relationships | a list of occurrences and relationships, no graph to drag |
| Value lists | 🟡 | File › Manage › Value Lists… | no list from another file, no “re-sort values based on” |
| Accounts and privilege sets | ✅ | File › Manage › Security… | |
| Change the account password | ❌ | File › Change Password… (greyed) | no Change Password dialog |
| Custom functions | ✅ | File › Manage › Custom Functions… | |
| External data sources | ❌ | File › Manage › External Data Sources… (greyed) | no other files or ODBC sources in the graph |
| Container storage settings | ❌ | File › Manage › Containers… (greyed) | no Manage Containers dialog |
| File options (open layout, triggers, spelling, text) | ✅ | File › File Options… | |
| Encryption at rest | ✅ | File › Save a Copy As… (encrypted), password at open | |
| Recover a damaged file | ✅ | File › Recover… (desktop) | |
| Share or host a file | ❌ | File › Sharing (greyed) | no server |

### Layouts

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Layout mode, place fields | ✅ | View › Layout Mode; Field tool › Specify Field | |
| Text, lines, rectangles, ovals | 🟡 | tool palette | no rounded rectangle, no picture insertion |
| Portals | ✅ | Portal tool › Portal Setup; Format › Portal Setup… | |
| Tab controls | ✅ | Tab control tool › Tab Control Setup | |
| Slide controls, popovers, button bars | ✅ | their tools and setup dialogs | Popover Button Setup, Show Popover and Button Bar Setup are greyed in the Format menu |
| Buttons that perform a script with a parameter | ✅ | Button tool › Button Setup › Perform Script › Specify Script | |
| Web viewers, charts | ✅ | their tools and setup dialogs | |
| Field control styles (pop-up, drop-down, checkboxes, radio buttons, calendar) | ✅ | Inspector › Data › Control style | Insert › Field/Control › … items are greyed: the field tool makes edit boxes, the style is changed afterwards |
| Manage layouts: new, duplicate, delete, reorder, folders | ✅ | File › Manage › Layouts…; Layouts › New Layout/Report… | |
| Layout setup (views, layout script triggers) | ✅ | Layouts › Layout Setup… | |
| Parts | ✅ | Layouts › Part Setup…; Insert › Part… | |
| Themes | 🟡 | Layouts › Change Theme… | no Manage Themes, no saving a style to a theme |
| Text formatting (font, size, style) | 🟡 | Inspector › Appearance | Format › Size / Style / Line Spacing are greyed; no formatting bar |
| Arrange: group, align, distribute, resize, order, lock | 🟡 | Arrange menu | no Rotate, Add to Group, Remove from Group |
| Conditional formatting | ✅ | Format › Conditional Formatting… | |
| Object script triggers | ❌ | Format › Set Script Triggers… (greyed) | objects' triggers run when read from a file but cannot be set |
| Merge fields, symbols, layout calculations | ❌ | Insert menu (greyed) | |
| Guides, Objects pane, format painter, object style copy | ❌ | View, Edit, Format menus (greyed) | |
| Undo and redo in Layout mode | ✅ | Edit › Undo / Redo | |
| Go to another mode from Layout mode | 🟡 | View menu | only Browse mode; Find and Preview are greyed until Browse |

### Records

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| New, duplicate, delete records | ✅ | Records menu, status toolbar | |
| Type, commit, revert, undo | ✅ | fields; Records › Commit / Revert; Edit › Undo | |
| Related records in a portal (creation row, delete a row) | ✅ | portal rows; Records › Delete (Ctrl+E) | |
| Pick from a value list (pop-up, drop-down, checkboxes…) | ✅ | the field's control | |
| Form, list and table views | ✅ | View › View as …; status toolbar | |
| Replace Field Contents, Find/Replace | ✅ | Records › Replace Field Contents…; Edit › Find/Replace (Browse) | not in Find or Layout mode |
| Import records (file, folder, XML, ODBC) | ✅ | File › Import Records (Browse) | |
| Export records | ✅ | File › Export Records… (Browse) | |
| Insert date, time, user name | 🟡 | Insert menu (Browse) | not into find requests |
| Copy a whole record | ❌ | Edit › Copy (greyed with no field active) | copies only from a field being edited |
| Spelling | ✅ | Edit › Spelling | not layout text |

### Find and sort

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Find mode: requests, operators, omit | ✅ | View › Find Mode; Requests menu | |
| Constrain, extend, modify last find | ✅ | Requests / Records menus | |
| Quick Find | ✅ | status toolbar | |
| Saved and recent finds | ✅ | Records › Saved Finds | |
| Sort records | ✅ | Records › Sort Records… | |
| Show all, omit, show omitted only | ✅ | Records menu | |

### Scripts

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Create, edit, delete scripts; steps and their options | ✅ | Scripts › Script Workspace… | |
| Script folders | ✅ | Script Workspace › New Folder, ▲ ▼ | |
| Run scripts (menu, buttons, triggers) | ✅ | Scripts menu, buttons, Layout Setup / File Options triggers | |
| Debugger and Data Viewer | ✅ | Tools › Script Debugger / Data Viewer | |
| Script steps | 🟡 | Script Workspace palette | 132 full + 28 partial of 222 steps; 62 return FileMaker's own desktop error (AI, server, plug-ins, iOS) — see COVERAGE.md |
| Close the Script Workspace with unsaved changes | 🟡 | its window's close box | no “save changes?” question: the changes stay unsaved until Save or File › Save, and Specify Script does not list a new script until then |
| Custom menus | ❌ | Tools › Custom Menus (greyed) | |

### Output

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Preview mode | ✅ | View › Preview Mode | |
| Print | 🟡 | File › Print… (Browse, Preview) | never compared with FileMaker's output; no Print Setup dialog; not from Find or Layout mode |
| Save records as PDF or Excel | ✅ | File › Save/Send Records As | |
| Save a copy as XML | ✅ | Tools › Save a Copy as XML… | |
| Snapshot links, send mail or link | ❌ | File › Save/Send Records As, File › Send (greyed) | |
| Database Design Report | ❌ | Tools › Database Design Report… (greyed) | |

### Other

| Capability | Status | Where in the UI | Gap |
|------------|:------:|-----------------|-----|
| Several windows: new, tile, cascade, pick | 🟡 | Window menu | no Hide / Show Window, no Bring All to Front, no new window from Layout mode |
| Preferences | ✅ | Edit › Preferences… | |
| French or English interface | ✅ | Edit › Preferences… › Language | |
| Add-ons: install, create | ✅ | Tools › Add-ons…, Tools › Create Add-on… | |
| Help pages, update check | ❌ | Help menu (greyed) | |
| Web version | 🟡 | the browser build | Save downloads the file; web viewers are sandboxed iframes |

## Top gaps

1. **Closing a file loses unsaved changes without asking.** FileMaker saves as you go;
   BaseCraft writes only on File › Save, and File › Close does not ask.
2. **No object script triggers from the UI** (Format › Set Script Triggers… is greyed).
3. **No text formatting from the menus** (Format › Size / Style, formatting bar): the
   Inspector only.
4. **No relationships graph**: relationships are a list in Manage Database.
5. **Printing is unchecked** against FileMaker, with no Print Setup.
6. **No Change Password, External Data Sources, Manage Containers, Manage Themes,
   custom menus.**
